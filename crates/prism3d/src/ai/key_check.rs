//! Whether the deployment's settings key is the one saved provider keys were sealed with. A lost key
//! file replaced by a new one must not seal new keys while the old ones wait for the old file: a
//! restored file would then leave the new ones unreadable. The check is made at start, and again by
//! every save that seals a key, so a process still holding another key seals nothing.

use sqlx::PgConnection;
use sqlx::PgPool;
use uuid::Uuid;

use super::provider::Kind;
use super::store::Scope;
use super::vault::SettingsKey;

/// How the settings key stands against the database.
enum Standing {
    /// It opens the stored check value.
    Current,
    /// Keys are saved under another settings key.
    Other,
    /// No key is saved, or no check value yet: it may become the key.
    Free,
}

/// The settings key to seal with, if any. One that is not the key saved keys were sealed with is
/// refused, and logged, unless `replace` says to adopt it: the operator has lost the old key for
/// good, so the keys it sealed are forgotten and each person enters theirs again.
pub async fn checked(
    pool: &PgPool,
    key: Option<SettingsKey>,
    replace: bool,
) -> Result<Option<SettingsKey>, sqlx::Error> {
    let Some(key) = key else {
        return Ok(None);
    };
    match standing(pool, &key).await? {
        Standing::Current => Ok(Some(key)),
        Standing::Other if !replace => {
            tracing::error!(
                "PRISM3D_SETTINGS_KEY_FILE holds a key other than the one saved AI provider keys \
                 were sealed with. Restore that file, or set PRISM3D_SETTINGS_KEY_REPLACE=true to \
                 forget those keys. Until then no new key is saved."
            );
            Ok(None)
        }
        Standing::Other | Standing::Free => adopt(pool, &key).await.map(|()| Some(key)),
    }
}

async fn standing(pool: &PgPool, key: &SettingsKey) -> Result<Standing, sqlx::Error> {
    let stored: Option<Vec<u8>> = sqlx::query_scalar("select sealed from ai_settings_key_check")
        .fetch_optional(pool)
        .await?;
    if stored
        .as_deref()
        .is_some_and(|stored| key.opens_check(stored))
    {
        return Ok(Standing::Current);
    }
    let saved: bool = sqlx::query_scalar(
        "select exists (select 1 from ai_providers where sealed_key is not null)",
    )
    .fetch_one(pool)
    .await?;
    Ok(if stored.is_some() && saved {
        Standing::Other
    } else {
        Standing::Free
    })
}

/// Makes `key` the one the database names, forgetting any saved key it does not open. A native
/// provider cannot stay without a key, so it is removed; an OpenAI-compatible one keeps its address.
async fn adopt(pool: &PgPool, key: &SettingsKey) -> Result<(), sqlx::Error> {
    let sealed = key
        .seal_check()
        .ok_or_else(|| sqlx::Error::Protocol("sealing the settings key check failed".into()))?;
    let mut change = pool.begin().await?;
    let lost = unopened(&mut change, key).await?;
    if !lost.is_empty() {
        tracing::warn!(
            "forgetting {} AI provider keys sealed with another settings key",
            lost.len()
        );
    }
    sqlx::query("delete from ai_providers where id = any($1) and kind <> 'openai_compatible'")
        .bind(&lost)
        .execute(&mut *change)
        .await?;
    sqlx::query("update ai_providers set sealed_key = null where id = any($1)")
        .bind(&lost)
        .execute(&mut *change)
        .await?;
    sqlx::query(
        "insert into ai_settings_key_check (sealed) values ($1) \
         on conflict (only_row) do update set sealed = excluded.sealed",
    )
    .bind(sealed)
    .execute(&mut *change)
    .await?;
    change.commit().await
}

/// The saved providers whose key `key` does not open.
async fn unopened(change: &mut PgConnection, key: &SettingsKey) -> Result<Vec<Uuid>, sqlx::Error> {
    let saved: Vec<(Uuid, Option<Uuid>, Kind, Vec<u8>)> = sqlx::query_as(
        "select id, profile_id, kind, sealed_key from ai_providers \
         where sealed_key is not null for update",
    )
    .fetch_all(&mut *change)
    .await?;
    Ok(saved
        .into_iter()
        .filter(|(_, profile, kind, sealed)| key.open(Scope::of(*profile), *kind, sealed).is_none())
        .map(|(id, ..)| id)
        .collect())
}

/// Whether `key` is still the one the database names, checked inside a save. The first save on a
/// database with no check value yet makes `key` the one.
pub async fn still_current(
    change: &mut PgConnection,
    key: &SettingsKey,
) -> Result<bool, sqlx::Error> {
    if let Some(sealed) = key.seal_check() {
        sqlx::query(
            "insert into ai_settings_key_check (sealed) values ($1) on conflict (only_row) do nothing",
        )
        .bind(sealed)
        .execute(&mut *change)
        .await?;
    }
    let stored: Vec<u8> = sqlx::query_scalar("select sealed from ai_settings_key_check for share")
        .fetch_one(&mut *change)
        .await?;
    Ok(key.opens_check(&stored))
}
