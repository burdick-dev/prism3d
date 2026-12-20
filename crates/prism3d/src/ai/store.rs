//! The server's connected AI providers (ADR 0027), which every profile uses. A provider is only the
//! connection: each profile chooses, for each feature, a model from those the providers list.

use sqlx::PgConnection;
use sqlx::PgPool;
use sqlx::types::chrono::DateTime;
use sqlx::types::chrono::Utc;
use uuid::Uuid;

use super::key_check::still_current;
use super::provider::Kind;
use super::vault::SettingsKey;

/// A provider as it is kept.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Saved {
    pub id: Uuid,
    pub kind: Kind,
    pub address: Option<String>,
    pub confirmed_host: Option<String>,
    pub sealed_key: Option<Vec<u8>>,
    pub updated_at: DateTime<Utc>,
}

/// What a save writes.
pub struct Writing<'a> {
    pub kind: Kind,
    pub address: Option<&'a str>,
    pub confirmed_host: Option<&'a str>,
    pub sealed_key: Option<&'a [u8]>,
    /// The settings key a new key was sealed with.
    pub sealed_by: Option<&'a SettingsKey>,
    /// Without a new key, whether the change was checked with the saved key, at the address it
    /// keeps. Another change that moves the provider meanwhile then refuses it.
    pub keeps_key: bool,
}

/// How a save ended. Nothing is written unless it is `Saved`.
#[derive(Debug)]
pub enum Outcome {
    Saved(Saved),
    /// No such provider.
    Missing,
    /// The same kind at the same address is already connected.
    Duplicate,
    /// A native provider would be left without a key.
    KeyNeeded,
    /// The new key was sealed with a settings key other than the one the database names.
    KeyMismatch,
    /// Another change saved the provider after the form was read, or moved it after this one was
    /// checked with its saved key.
    Changed,
}

macro_rules! columns {
    () => {
        "id, kind, address, confirmed_host, sealed_key, updated_at"
    };
}

/// The providers, in the order they were added.
pub async fn list(pool: &PgPool) -> Result<Vec<Saved>, sqlx::Error> {
    sqlx::query_as(concat!(
        "select ",
        columns!(),
        " from ai_providers where kind = any($1) order by created_at, id"
    ))
    .bind(Kind::KNOWN)
    .fetch_all(pool)
    .await
}

/// The provider `id`, if it is connected.
pub async fn one(pool: &PgPool, id: Uuid) -> Result<Option<Saved>, sqlx::Error> {
    sqlx::query_as(concat!(
        "select ",
        columns!(),
        " from ai_providers where id = $1 and kind = any($2)"
    ))
    .bind(id)
    .bind(Kind::KNOWN)
    .fetch_optional(pool)
    .await
}

/// Connects a new provider as `id`, the id its key was sealed for.
pub async fn add(pool: &PgPool, id: Uuid, writing: &Writing<'_>) -> Result<Outcome, sqlx::Error> {
    let mut change = pool.begin().await?;
    if let Some(refused) = key_needed(writing, writing.sealed_key) {
        return Ok(refused);
    }
    if let Some(refused) = refusal(&mut change, writing).await? {
        return Ok(refused);
    }
    let added: Option<Saved> = sqlx::query_as(concat!(
        "insert into ai_providers (id, kind, address, confirmed_host, sealed_key) ",
        "values ($1, $2, $3, $4, $5) on conflict do nothing returning ",
        columns!()
    ))
    .bind(id)
    .bind(writing.kind)
    .bind(writing.address)
    .bind(writing.confirmed_host)
    .bind(writing.sealed_key)
    .fetch_optional(&mut *change)
    .await?;
    change.commit().await?;
    Ok(added.map_or(Outcome::Duplicate, Outcome::Saved))
}

/// Saves ChatGPT's sign-in as `id`: connects it, or replaces the sign-in the provider `id` has.
/// Another ChatGPT provider connected meanwhile is a duplicate, since it is connected once.
pub async fn sign_in(
    pool: &PgPool,
    id: Uuid,
    writing: &Writing<'_>,
) -> Result<Outcome, sqlx::Error> {
    let mut change = pool.begin().await?;
    if let Some(refused) = refusal(&mut change, writing).await? {
        return Ok(refused);
    }
    let saved = sqlx::query_as(concat!(
        "insert into ai_providers (id, kind, sealed_key) values ($1, $2, $3) ",
        "on conflict (id) do update set sealed_key = excluded.sealed_key, updated_at = now() ",
        "returning ",
        columns!()
    ))
    .bind(id)
    .bind(writing.kind)
    .bind(writing.sealed_key)
    .fetch_one(&mut *change)
    .await;
    let outcome = written(saved)?;
    change.commit().await?;
    Ok(outcome)
}

/// A write's outcome: saved, or a duplicate of a provider connected once.
fn written(saved: Result<Saved, sqlx::Error>) -> Result<Outcome, sqlx::Error> {
    match saved {
        Ok(saved) => Ok(Outcome::Saved(saved)),
        Err(sqlx::Error::Database(error)) if error.is_unique_violation() => Ok(Outcome::Duplicate),
        Err(error) => Err(error),
    }
}

/// Changes a provider. Without a new key, the one it has stays while its address does. The row is
/// locked first, so a key another change puts in meanwhile is never undone.
pub async fn change(
    pool: &PgPool,
    id: Uuid,
    revision: DateTime<Utc>,
    writing: &Writing<'_>,
) -> Result<Outcome, sqlx::Error> {
    let mut change = pool.begin().await?;
    if let Some(refused) = refusal(&mut change, writing).await? {
        return Ok(refused);
    }
    let current: Option<Saved> = sqlx::query_as(concat!(
        "select ",
        columns!(),
        " from ai_providers where id = $1 and kind = any($2) for update"
    ))
    .bind(id)
    .bind(Kind::KNOWN)
    .fetch_optional(&mut *change)
    .await?;
    let sealed = match current {
        None => return Ok(Outcome::Missing),
        Some(current) if current.updated_at != revision || moved(&current, writing) => {
            return Ok(Outcome::Changed);
        }
        Some(current) => kept_key(current, writing),
    };
    // A native provider takes no address, so an edit keeps its key; the table refuses one without.
    let outcome = update(&mut change, id, writing, sealed).await?;
    change.commit().await?;
    Ok(outcome)
}

/// Whether the provider is no longer where the change was checked with its saved key.
fn moved(current: &Saved, writing: &Writing<'_>) -> bool {
    writing.keeps_key && current.address.as_deref() != writing.address
}

/// The key to keep: the new one, else the one the provider has while its address stays.
fn kept_key(current: Saved, writing: &Writing<'_>) -> Option<Vec<u8>> {
    match writing.sealed_key {
        Some(new) => Some(new.to_vec()),
        None if current.address.as_deref() == writing.address => current.sealed_key,
        None => None,
    }
}

async fn update(
    change: &mut PgConnection,
    id: Uuid,
    writing: &Writing<'_>,
    sealed: Option<Vec<u8>>,
) -> Result<Outcome, sqlx::Error> {
    let updated = sqlx::query_as(concat!(
        "update ai_providers set address = $2, confirmed_host = $3, sealed_key = $4, ",
        "updated_at = now() where id = $1 returning ",
        columns!()
    ))
    .bind(id)
    .bind(writing.address)
    .bind(writing.confirmed_host)
    .bind(sealed)
    .fetch_one(change)
    .await;
    written(updated)
}

/// Why a save that would keep `sealed` is refused, if it is.
/// A save that seals a key first holds the settings key's check value, before any provider row,
/// in the order the start-up check takes them, so the two never wait on each other.
async fn refusal(
    change: &mut PgConnection,
    writing: &Writing<'_>,
) -> Result<Option<Outcome>, sqlx::Error> {
    match writing.sealed_by {
        Some(key) if !still_current(change, key).await? => Ok(Some(Outcome::KeyMismatch)),
        _ => Ok(None),
    }
}

/// A native provider is never left without a key.
fn key_needed(writing: &Writing<'_>, sealed: Option<&[u8]>) -> Option<Outcome> {
    (writing.kind.native() && sealed.is_none()).then_some(Outcome::KeyNeeded)
}

/// Removes the provider `id`; answers what it was, or none when it was not connected.
pub async fn remove(pool: &PgPool, id: Uuid) -> Result<Option<Saved>, sqlx::Error> {
    sqlx::query_as(concat!(
        "delete from ai_providers where id = $1 and kind = any($2) returning ",
        columns!()
    ))
    .bind(id)
    .bind(Kind::KNOWN)
    .fetch_optional(pool)
    .await
}
