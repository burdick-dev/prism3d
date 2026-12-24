//! The only code that reads or writes `api_clients` and `api_tokens`.

use crate::database::{Engine, Pool, Transaction, query_pool, query_tx};
use std::net::IpAddr;

use chrono::{DateTime, Utc};
use sea_query::{Expr, ExprTrait, Func, JoinType, OnConflict, Order, Query};
use serde::Serialize;
use sqlx::{Decode, Postgres, Sqlite, Type, error::BoxDynError, types::Json};
use uuid::Uuid;

/// A client in use, as settings lists it. Its secret is never read back.
#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct Client {
    pub id: Uuid,
    pub name: String,
    #[sqlx(try_from = "Scopes")]
    pub scopes: Vec<String>,
    pub created_at: DateTime<Utc>,
    pub last_token_at: Option<DateTime<Utc>>,
    /// When it last called the public API with a token, and from where, as the trusted proxies
    /// pass the address on (ADR 0025).
    pub last_request_at: Option<DateTime<Utc>>,
    pub last_address: Option<String>,
}

const CLIENTS: &str = "api_clients";
const TOKENS: &str = "api_tokens";
const CLIENT: [&str; 6] = [
    "id",
    "name",
    "scopes",
    "created_at",
    "last_token_at",
    "last_request_at",
];

struct Scopes(Vec<String>);

impl From<Scopes> for Vec<String> {
    fn from(scopes: Scopes) -> Self {
        scopes.0
    }
}

impl Type<Postgres> for Scopes {
    fn type_info() -> <Postgres as sqlx::Database>::TypeInfo {
        <Vec<String> as Type<Postgres>>::type_info()
    }
}

impl Decode<'_, Postgres> for Scopes {
    fn decode(value: <Postgres as sqlx::Database>::ValueRef<'_>) -> Result<Self, BoxDynError> {
        <Vec<String> as Decode<Postgres>>::decode(value).map(Self)
    }
}

impl Type<Sqlite> for Scopes {
    fn type_info() -> <Sqlite as sqlx::Database>::TypeInfo {
        <Json<Vec<String>> as Type<Sqlite>>::type_info()
    }
}

impl Decode<'_, Sqlite> for Scopes {
    fn decode(value: <Sqlite as sqlx::Database>::ValueRef<'_>) -> Result<Self, BoxDynError> {
        <Json<Vec<String>> as Decode<Sqlite>>::decode(value).map(|scopes| Self(scopes.0))
    }
}

fn scopes_value(engine: Engine, scopes: &[String]) -> Expr {
    match engine {
        Engine::Postgres => Expr::val(scopes.to_vec()),
        Engine::Sqlite => Expr::val(serde_json::json!(scopes)),
    }
}

fn last_address(engine: Engine) -> Expr {
    match engine {
        Engine::Postgres => Func::cust("host").arg(Expr::col("last_address")).into(),
        Engine::Sqlite => Expr::col("last_address"),
    }
}

/// The clients in use, oldest first.
pub async fn list(pool: &Pool) -> Result<Vec<Client>, sqlx::Error> {
    query_pool!(
        pool,
        Query::select()
            .columns(CLIENT)
            .expr_as(last_address(pool.engine()), "last_address")
            .from(CLIENTS)
            .and_where(Expr::col("revoked_at").is_null())
            .order_by("created_at", Order::Asc)
            .order_by("id", Order::Asc),
        query_as_with,
        fetch_all
    )
}

/// Adds a client, or answers `None` when a client in use already has its name.
pub async fn register(
    change: &mut Transaction<'_>,
    name: &str,
    scopes: &[String],
    secret_hash: &[u8],
) -> Result<Option<Client>, sqlx::Error> {
    let engine = change.engine();
    let address = match engine {
        Engine::Postgres => Expr::cust("host(last_address) AS last_address"),
        Engine::Sqlite => Expr::col("last_address"),
    };
    let mut insert = Query::insert();
    insert
        .into_table(CLIENTS)
        .columns(["id", "name", "scopes", "secret_hash"])
        .values([
            Expr::val(Uuid::new_v4()),
            Expr::val(name),
            scopes_value(engine, scopes),
            Expr::val(secret_hash),
        ])
        .expect("each client column has one value")
        .returning(Query::returning().exprs(CLIENT.map(Expr::col).into_iter().chain([address])));
    if engine == Engine::Sqlite {
        insert.on_conflict(
            OnConflict::new()
                .expr(Func::lower(Expr::col("name")))
                .target_and_where(Expr::col("revoked_at").is_null())
                .do_nothing()
                .to_owned(),
        );
    }
    let added = query_tx!(change, insert, query_as_with, fetch_optional);
    match added {
        Err(error) if name_taken(&error) => Ok(None),
        result => result,
    }
}

fn name_taken(error: &sqlx::Error) -> bool {
    error
        .as_database_error()
        .and_then(|error| error.constraint())
        .is_some_and(|constraint| constraint == "api_clients_name_in_use")
}

/// Revokes a client in use and ends its tokens. `false` when no client in use has that id.
pub async fn revoke(change: &mut Transaction<'_>, id: Uuid) -> Result<bool, sqlx::Error> {
    let revoked = query_tx!(
        &mut *change,
        Query::update()
            .table(CLIENTS)
            .value("revoked_at", crate::database::now(change.engine()))
            .and_where(Expr::col("id").eq(id))
            .and_where(Expr::col("revoked_at").is_null()),
        query_with,
        execute
    )?
    .rows_affected()
        == 1;
    query_tx!(
        change,
        Query::delete()
            .from_table(TOKENS)
            .and_where(Expr::col("client_id").eq(id)),
        query_with,
        execute
    )?;
    Ok(revoked)
}

/// The secret's hash and the scopes of the client in use with `id`.
pub async fn credentials(
    pool: &Pool,
    id: Uuid,
) -> Result<Option<(Vec<u8>, Vec<String>)>, sqlx::Error> {
    let row: Option<(Vec<u8>, Scopes)> = query_pool!(
        pool,
        Query::select()
            .columns(["secret_hash", "scopes"])
            .from(CLIENTS)
            .and_where(Expr::col("id").eq(id))
            .and_where(Expr::col("revoked_at").is_null()),
        query_as_with,
        fetch_optional
    )?;
    Ok(row.map(|(hash, scopes)| (hash, scopes.0)))
}

/// Keeps a token for `client` until `expires_at`, and clears tokens that have ended. Nothing is
/// kept if the client was revoked since its secret was checked.
pub async fn issue(
    pool: &Pool,
    client: Uuid,
    scopes: &[String],
    token_hash: &[u8],
    expires_at: DateTime<Utc>,
) -> Result<bool, sqlx::Error> {
    let mut change = pool.begin().await?;
    query_tx!(
        &mut change,
        Query::delete()
            .from_table(TOKENS)
            .and_where(Expr::col("expires_at").lte(crate::database::now(change.engine()))),
        query_with,
        execute
    )?;
    let in_use = query_tx!(
        &mut change,
        Query::update()
            .table(CLIENTS)
            .value("last_token_at", crate::database::now(change.engine()))
            .and_where(Expr::col("id").eq(client))
            .and_where(Expr::col("revoked_at").is_null()),
        query_with,
        execute
    )?
    .rows_affected()
        == 1;
    if in_use {
        query_tx!(
            &mut change,
            Query::insert()
                .into_table(TOKENS)
                .columns(["token_hash", "client_id", "scopes", "expires_at"])
                .values([
                    Expr::val(token_hash),
                    Expr::val(client),
                    scopes_value(change.engine(), scopes),
                    Expr::val(expires_at),
                ])
                .expect("each token column has one value"),
            query_with,
            execute
        )?;
    }
    change.commit().await?;
    Ok(in_use)
}

/// The client and scopes of a token that still works: not expired, and its client not revoked.
pub async fn bearer(
    pool: &Pool,
    token_hash: &[u8],
) -> Result<Option<(Uuid, Vec<String>)>, sqlx::Error> {
    let row: Option<(Uuid, Scopes)> = query_pool!(
        pool,
        Query::select()
            .columns([(TOKENS, "client_id"), (TOKENS, "scopes")])
            .from(TOKENS)
            .join(
                JoinType::InnerJoin,
                CLIENTS,
                Expr::col((CLIENTS, "id")).equals((TOKENS, "client_id")),
            )
            .and_where(Expr::col((TOKENS, "token_hash")).eq(token_hash))
            .and_where(Expr::col((TOKENS, "expires_at")).gt(crate::database::now(pool.engine())))
            .and_where(Expr::col((CLIENTS, "revoked_at")).is_null()),
        query_as_with,
        fetch_optional
    )?;
    Ok(row.map(|(client, scopes)| (client, scopes.0)))
}

/// Notes that `client` called the public API now, from `address` when it could be told.
pub async fn seen(pool: &Pool, client: Uuid, address: Option<IpAddr>) -> Result<(), sqlx::Error> {
    let address = Expr::val(address.map(|address| address.to_string()));
    let address = match pool.engine() {
        Engine::Postgres => Func::cast_as(address, "inet").into(),
        Engine::Sqlite => address,
    };
    query_pool!(
        pool,
        Query::update()
            .table(CLIENTS)
            .value("last_request_at", crate::database::now(pool.engine()))
            .value("last_address", address)
            .and_where(Expr::col("id").eq(client)),
        query_with,
        execute
    )?;
    Ok(())
}
