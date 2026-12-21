//! Keeping ChatGPT sign-ins: those started and not yet finished, this server's host and client ids,
//! and the saved sign-in, refreshed one request at a time.

use sqlx::PgConnection;
use sqlx::PgPool;
use sqlx::types::chrono::DateTime;
use sqlx::types::chrono::Utc;
use uuid::Uuid;

use super::sign_in::Host;
use super::sign_in::Pending;
use super::sign_in::Replacing;
use crate::ai::store::Outcome;
use crate::ai::store::Saved;
use crate::ai::store::Writing;
use crate::ai::store::refusal;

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

/// Starts a sign-in for `profile`; those left unfinished past their time are forgotten.
pub async fn begin(pool: &PgPool, profile: Uuid, pending: &Pending) -> Result<(), sqlx::Error> {
    sqlx::query("delete from ai_chatgpt_sign_ins where expires_at <= now()")
        .execute(pool)
        .await?;
    sqlx::query(
        "insert into ai_chatgpt_sign_ins \
         (state, verifier, nonce, client_id, replaces, revision, expires_at, profile_id) \
         values ($1, $2, $3, $4, $5, $6, now() + make_interval(mins => $7), $8)",
    )
    .bind(&pending.state)
    .bind(&pending.verifier)
    .bind(&pending.nonce)
    .bind(&pending.client_id)
    .bind(pending.replaces.map(|replacing| replacing.id))
    .bind(pending.replaces.map(|replacing| replacing.revision))
    .bind(MINUTES_TO_FINISH)
    .bind(profile)
    .execute(pool)
    .await
    .map(|_| ())
}

#[derive(sqlx::FromRow)]
struct Started {
    state: String,
    verifier: String,
    nonce: String,
    client_id: Option<String>,
    replaces: Option<Uuid>,
    revision: Option<DateTime<Utc>>,
}

impl From<Started> for Pending {
    fn from(started: Started) -> Self {
        let replaces = started.replaces.zip(started.revision);
        Self {
            state: started.state,
            verifier: started.verifier,
            nonce: started.nonce,
            client_id: started.client_id,
            replaces: replaces.map(|(id, revision)| Replacing { id, revision }),
        }
    }
}

/// The sign-in `state` names, while `profile`, which started it, may still finish it; it stays until
/// it is taken.
pub async fn find(
    pool: &PgPool,
    profile: Uuid,
    state: &str,
) -> Result<Option<Pending>, sqlx::Error> {
    let found: Option<Started> = sqlx::query_as(
        "select state, verifier, nonce, client_id, replaces, revision from ai_chatgpt_sign_ins \
         where state = $1 and profile_id = $2 and expires_at > now()",
    )
    .bind(state)
    .bind(profile)
    .fetch_optional(pool)
    .await?;
    Ok(found.map(Pending::from))
}

/// Takes the sign-in `state` names for `profile`, so it is finished once; false once it expired or
/// was taken.
pub async fn take(pool: &PgPool, profile: Uuid, state: &str) -> Result<bool, sqlx::Error> {
    let taken = sqlx::query(
        "delete from ai_chatgpt_sign_ins where state = $1 and profile_id = $2 and expires_at > now()",
    )
    .bind(state)
    .bind(profile)
    .execute(pool)
    .await?;
    Ok(taken.rows_affected() == 1)
}

/// What finishing a sign-in saves.
pub struct Saving<'a> {
    pub id: Uuid,
    /// The profile that signed in, whose connection it is.
    pub owner: Uuid,
    /// The revision of the connection `id` it replaces; none to connect ChatGPT where none is.
    pub replaces: Option<DateTime<Utc>>,
    pub client_id: &'a str,
    pub writing: &'a Writing<'a>,
}

/// Saves a finished sign-in with the client id it was issued, together or not at all. It is
/// saved only while ChatGPT is as the person saw it when they started: not connected, or the
/// connection they replace, unchanged.
pub async fn save(pool: &PgPool, saving: &Saving<'_>) -> Result<Outcome, sqlx::Error> {
    let mut change = pool.begin().await?;
    if let Some(refused) = refusal(&mut change, saving.writing).await? {
        return Ok(refused);
    }
    let saved = written(&mut change, saving).await?;
    let kept = issued(&mut change, saving.client_id).await?;
    match saved.filter(|_| kept) {
        Some(saved) => {
            change.commit().await?;
            Ok(Outcome::Saved(saved))
        }
        None => Ok(Outcome::Changed),
    }
}

/// Connects ChatGPT for the profile `$3`, unless it already is.
const CONNECT: &str = "insert into ai_providers (id, kind, sealed_key, owner_id) \
     values ($1, 'chatgpt', $2, $3) on conflict do nothing \
     returning id, owner_id, kind, address, confirmed_host, sealed_key, updated_at";

/// Replaces the sign-in of the profile `$3`'s connection `$1`, if it is still at revision `$4`.
const REPLACE: &str = "update ai_providers set sealed_key = $2, updated_at = now() \
     where id = $1 and kind = 'chatgpt' and owner_id = $3 and updated_at = $4 \
     returning id, owner_id, kind, address, confirmed_host, sealed_key, updated_at";

async fn written(
    change: &mut PgConnection,
    saving: &Saving<'_>,
) -> Result<Option<Saved>, sqlx::Error> {
    let query = match saving.replaces {
        None => sqlx::query_as(CONNECT),
        Some(_) => sqlx::query_as(REPLACE),
    };
    let query = query
        .bind(saving.id)
        .bind(saving.writing.sealed_key)
        .bind(saving.owner);
    match saving.replaces {
        Some(revision) => query.bind(revision).fetch_optional(change).await,
        None => query.fetch_optional(change).await,
    }
}

/// Keeps the client id OpenAI issued this server at its first sign-in. Answers whether
/// `client_id` is the one kept: another first sign-in that finished meanwhile keeps its own.
async fn issued(change: &mut PgConnection, client_id: &str) -> Result<bool, sqlx::Error> {
    let kept: String = sqlx::query_scalar(
        "update ai_chatgpt_host set client_id = coalesce(client_id, $1) returning client_id",
    )
    .bind(client_id)
    .fetch_one(change)
    .await?;
    Ok(kept == client_id)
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
