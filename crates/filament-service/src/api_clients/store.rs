//! The only code that reads or writes `api_clients` and `api_tokens`.

use std::net::IpAddr;

use chrono::DateTime;
use chrono::Utc;
use serde::Serialize;
use sqlx::PgPool;
use sqlx::PgTransaction;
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

const CLIENT: &str = "id, name, scopes, created_at, last_token_at, last_request_at, host(last_address) as last_address";

/// The clients in use, oldest first.
pub async fn list(pool: &PgPool) -> Result<Vec<Client>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "select {CLIENT} from api_clients where revoked_at is null order by created_at, id"
    )))
    .fetch_all(pool)
    .await
}

/// Adds a client, or answers `None` when a client in use already has its name.
pub async fn register(
    change: &mut PgTransaction<'_>,
    name: &str,
    scopes: &[String],
    secret_hash: &[u8],
) -> Result<Option<Client>, sqlx::Error> {
    let added = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "insert into api_clients (id, name, scopes, secret_hash) values ($1, $2, $3, $4) \
         returning {CLIENT}"
    )))
    .bind(Uuid::new_v4())
    .bind(name)
    .bind(scopes)
    .bind(secret_hash)
    .fetch_one(&mut **change)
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
pub async fn revoke(change: &mut PgTransaction<'_>, id: Uuid) -> Result<bool, sqlx::Error> {
    let revoked = sqlx::query(
        "update api_clients set revoked_at = now() where id = $1 and revoked_at is null",
    )
    .bind(id)
    .execute(&mut **change)
    .await?
    .rows_affected()
        == 1;
    sqlx::query("delete from api_tokens where client_id = $1")
        .bind(id)
        .execute(&mut **change)
        .await?;
    Ok(revoked)
}

/// The secret's hash and the scopes of the client in use with `id`.
pub async fn credentials(
    pool: &PgPool,
    id: Uuid,
) -> Result<Option<(Vec<u8>, Vec<String>)>, sqlx::Error> {
    sqlx::query_as(
        "select secret_hash, scopes from api_clients where id = $1 and revoked_at is null",
    )
    .bind(id)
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
    sqlx::query("delete from api_tokens where expires_at <= now()")
        .execute(&mut *change)
        .await?;
    let in_use = sqlx::query(
        "update api_clients set last_token_at = now() where id = $1 and revoked_at is null",
    )
    .bind(client)
    .execute(&mut *change)
    .await?
    .rows_affected()
        == 1;
    if in_use {
        sqlx::query(
            "insert into api_tokens (token_hash, client_id, scopes, expires_at) \
             values ($1, $2, $3, $4)",
        )
        .bind(token_hash)
        .bind(client)
        .bind(scopes)
        .bind(expires_at)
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
    sqlx::query_as(
        "select t.client_id, t.scopes from api_tokens t join api_clients c on c.id = t.client_id \
         where t.token_hash = $1 and t.expires_at > now() and c.revoked_at is null",
    )
    .bind(token_hash)
    .fetch_optional(pool)
    .await
}

/// Notes that `client` called the public API now, from `address` when it could be told.
pub async fn seen(pool: &PgPool, client: Uuid, address: Option<IpAddr>) -> Result<(), sqlx::Error> {
    sqlx::query(
        "update api_clients set last_request_at = now(), last_address = $2::inet where id = $1",
    )
    .bind(client)
    .bind(address.map(|address| address.to_string()))
    .execute(pool)
    .await?;
    Ok(())
}
