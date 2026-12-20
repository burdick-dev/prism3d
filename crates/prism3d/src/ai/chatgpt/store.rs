//! Keeping ChatGPT sign-ins: those started and not yet finished, this server's host and client ids,
//! and the saved sign-in, refreshed one request at a time.

use sqlx::PgConnection;
use sqlx::PgPool;
use uuid::Uuid;

use super::sign_in::Host;
use super::sign_in::Pending;

/// How long a started sign-in may wait to be finished.
const MINUTES_TO_FINISH: i32 = 10;

/// This server's host id, made at its first sign-in, and the client id OpenAI issued it, if any.
pub async fn host(pool: &PgPool) -> Result<Host, sqlx::Error> {
    sqlx::query("insert into ai_chatgpt_host (host_id) values ($1) on conflict do nothing")
        .bind(Uuid::new_v4())
        .execute(pool)
        .await?;
    let (host_id, client_id) = sqlx::query_as("select host_id, client_id from ai_chatgpt_host")
        .fetch_one(pool)
        .await?;
    Ok(Host { host_id, client_id })
}

/// Keeps the client id OpenAI issued this server at its first sign-in.
pub async fn issued(pool: &PgPool, client_id: &str) -> Result<(), sqlx::Error> {
    sqlx::query("update ai_chatgpt_host set client_id = $1 where client_id is null")
        .bind(client_id)
        .execute(pool)
        .await
        .map(|_| ())
}

/// Starts a sign-in; those left unfinished past their time are forgotten.
pub async fn begin(pool: &PgPool, pending: &Pending) -> Result<(), sqlx::Error> {
    sqlx::query("delete from ai_chatgpt_sign_ins where expires_at <= now()")
        .execute(pool)
        .await?;
    sqlx::query(
        "insert into ai_chatgpt_sign_ins (state, verifier, nonce, client_id, expires_at) \
         values ($1, $2, $3, $4, now() + make_interval(mins => $5))",
    )
    .bind(&pending.state)
    .bind(&pending.verifier)
    .bind(&pending.nonce)
    .bind(&pending.client_id)
    .bind(MINUTES_TO_FINISH)
    .execute(pool)
    .await
    .map(|_| ())
}

/// The sign-in `state` names, taken so it is finished once; none once it expired or was taken.
pub async fn take(pool: &PgPool, state: &str) -> Result<Option<Pending>, sqlx::Error> {
    let taken: Option<(String, String, String, Option<String>)> = sqlx::query_as(
        "delete from ai_chatgpt_sign_ins where state = $1 and expires_at > now() \
         returning state, verifier, nonce, client_id",
    )
    .bind(state)
    .fetch_optional(pool)
    .await?;
    Ok(taken.map(|(state, verifier, nonce, client_id)| Pending {
        state,
        verifier,
        nonce,
        client_id,
    }))
}

/// The connected ChatGPT provider, if there is one.
pub async fn connected(pool: &PgPool) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar("select id from ai_providers where kind = 'chatgpt'")
        .fetch_optional(pool)
        .await
}

/// The saved sign-in of the ChatGPT provider `id`, held until `change` ends so it is refreshed
/// once at a time.
pub async fn held(change: &mut PgConnection, id: Uuid) -> Result<Option<Vec<u8>>, sqlx::Error> {
    sqlx::query_scalar(
        "select sealed_key from ai_providers where id = $1 and kind = 'chatgpt' for update",
    )
    .bind(id)
    .fetch_optional(change)
    .await
}

/// Replaces the saved sign-in with a refreshed one. Its revision stays: nothing a person changed.
pub async fn refreshed(
    change: &mut PgConnection,
    id: Uuid,
    sealed: &[u8],
) -> Result<(), sqlx::Error> {
    sqlx::query("update ai_providers set sealed_key = $2 where id = $1")
        .bind(id)
        .bind(sealed)
        .execute(change)
        .await
        .map(|_| ())
}
