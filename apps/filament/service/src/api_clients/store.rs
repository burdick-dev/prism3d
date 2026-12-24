//! The only code that reads or writes `api_clients` and `api_tokens`.

use std::net::IpAddr;

use chrono::{DateTime, Utc};
use sea_query::{Expr, ExprTrait, Func, JoinType, Order, PostgresQueryBuilder, Query};
use sea_query_sqlx::SqlxBinder;
use serde::Serialize;
use sqlx::{AssertSqlSafe, PgConnection, PgPool};
use uuid::Uuid;

/// A client in use, as settings lists it. Its secret is never read back.
#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct Client {
    pub id: Uuid,
    pub name: String,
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

/// The clients in use, oldest first.
pub async fn list(pool: &PgPool) -> Result<Vec<Client>, sqlx::Error> {
    let (sql, args) = Query::select()
        .columns(CLIENT)
        .expr_as(
            Func::cust("host").arg(Expr::col("last_address")),
            "last_address",
        )
        .from(CLIENTS)
        .and_where(Expr::col("revoked_at").is_null())
        .order_by("created_at", Order::Asc)
        .order_by("id", Order::Asc)
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_all(pool)
        .await
}

/// Adds a client, or answers `None` when a client in use already has its name.
pub async fn register(
    change: &mut PgConnection,
    name: &str,
    scopes: &[String],
    secret_hash: &[u8],
) -> Result<Option<Client>, sqlx::Error> {
    let (sql, args) = Query::insert()
        .into_table(CLIENTS)
        .columns(["id", "name", "scopes", "secret_hash"])
        .values([
            Expr::val(Uuid::new_v4()),
            Expr::val(name),
            Expr::val(scopes.to_vec()),
            Expr::val(secret_hash),
        ])
        .expect("each client column has one value")
        .returning(
            Query::returning().exprs(
                CLIENT
                    .map(Expr::col)
                    .into_iter()
                    .chain([Expr::cust("host(last_address) AS last_address")]),
            ),
        )
        .build_sqlx(PostgresQueryBuilder);
    let added = sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_one(change)
        .await;
    match added {
        Ok(client) => Ok(Some(client)),
        Err(error) if name_taken(&error) => Ok(None),
        Err(error) => Err(error),
    }
}

fn name_taken(error: &sqlx::Error) -> bool {
    error
        .as_database_error()
        .and_then(|error| error.constraint())
        .is_some_and(|constraint| constraint == "api_clients_name_in_use")
}

/// Revokes a client in use and ends its tokens. `false` when no client in use has that id.
pub async fn revoke(change: &mut PgConnection, id: Uuid) -> Result<bool, sqlx::Error> {
    let (sql, args) = Query::update()
        .table(CLIENTS)
        .value("revoked_at", Expr::current_timestamp())
        .and_where(Expr::col("id").eq(id))
        .and_where(Expr::col("revoked_at").is_null())
        .build_sqlx(PostgresQueryBuilder);
    let revoked = sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut *change)
        .await?
        .rows_affected()
        == 1;
    let (sql, args) = Query::delete()
        .from_table(TOKENS)
        .and_where(Expr::col("client_id").eq(id))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(change)
        .await?;
    Ok(revoked)
}

/// The secret's hash and the scopes of the client in use with `id`.
pub async fn credentials(
    pool: &PgPool,
    id: Uuid,
) -> Result<Option<(Vec<u8>, Vec<String>)>, sqlx::Error> {
    let (sql, args) = Query::select()
        .columns(["secret_hash", "scopes"])
        .from(CLIENTS)
        .and_where(Expr::col("id").eq(id))
        .and_where(Expr::col("revoked_at").is_null())
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_optional(pool)
        .await
}

/// Keeps a token for `client` until `expires_at`, and clears tokens that have ended. Nothing is
/// kept if the client was revoked since its secret was checked.
pub async fn issue(
    pool: &PgPool,
    client: Uuid,
    scopes: &[String],
    token_hash: &[u8],
    expires_at: DateTime<Utc>,
) -> Result<bool, sqlx::Error> {
    let mut change = pool.begin().await?;
    let (sql, args) = Query::delete()
        .from_table(TOKENS)
        .and_where(Expr::col("expires_at").lte(Expr::current_timestamp()))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut *change)
        .await?;
    let (sql, args) = Query::update()
        .table(CLIENTS)
        .value("last_token_at", Expr::current_timestamp())
        .and_where(Expr::col("id").eq(client))
        .and_where(Expr::col("revoked_at").is_null())
        .build_sqlx(PostgresQueryBuilder);
    let in_use = sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut *change)
        .await?
        .rows_affected()
        == 1;
    if in_use {
        let (sql, args) = Query::insert()
            .into_table(TOKENS)
            .columns(["token_hash", "client_id", "scopes", "expires_at"])
            .values([
                Expr::val(token_hash),
                Expr::val(client),
                Expr::val(scopes.to_vec()),
                Expr::val(expires_at),
            ])
            .expect("each token column has one value")
            .build_sqlx(PostgresQueryBuilder);
        sqlx::query_with(AssertSqlSafe(sql), args)
            .execute(&mut *change)
            .await?;
    }
    change.commit().await?;
    Ok(in_use)
}

/// The client and scopes of a token that still works: not expired, and its client not revoked.
pub async fn bearer(
    pool: &PgPool,
    token_hash: &[u8],
) -> Result<Option<(Uuid, Vec<String>)>, sqlx::Error> {
    let (sql, args) = Query::select()
        .columns([(TOKENS, "client_id"), (TOKENS, "scopes")])
        .from(TOKENS)
        .join(
            JoinType::InnerJoin,
            CLIENTS,
            Expr::col((CLIENTS, "id")).equals((TOKENS, "client_id")),
        )
        .and_where(Expr::col((TOKENS, "token_hash")).eq(token_hash))
        .and_where(Expr::col((TOKENS, "expires_at")).gt(Expr::current_timestamp()))
        .and_where(Expr::col((CLIENTS, "revoked_at")).is_null())
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_optional(pool)
        .await
}

/// Notes that `client` called the public API now, from `address` when it could be told.
pub async fn seen(pool: &PgPool, client: Uuid, address: Option<IpAddr>) -> Result<(), sqlx::Error> {
    let (sql, args) = Query::update()
        .table(CLIENTS)
        .value("last_request_at", Expr::current_timestamp())
        .value(
            "last_address",
            Func::cast_as(address.map(|address| address.to_string()), "inet"),
        )
        .and_where(Expr::col("id").eq(client))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(pool)
        .await?;
    Ok(())
}
