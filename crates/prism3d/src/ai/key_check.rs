//! Whether the deployment's settings key is the one saved provider keys were sealed with. A lost key
//! file replaced by a new one must not seal new keys while the old ones wait for the old file: a
//! restored file would then leave the new ones unreadable.

use sqlx::PgPool;

use super::vault::SettingsKey;

/// The settings key to seal with, if any. One that does not open the stored check value while
/// sealed keys are kept is refused, and logged. Otherwise it becomes the key the check names.
pub async fn checked(
    pool: &PgPool,
    key: Option<SettingsKey>,
) -> Result<Option<SettingsKey>, sqlx::Error> {
    let Some(key) = key else {
        return Ok(None);
    };
    let stored = stored(pool).await?;
    if stored
        .as_deref()
        .is_some_and(|stored| key.opens_check(stored))
    {
        return Ok(Some(key));
    }
    if stored.is_some() && keys_saved(pool).await? {
        tracing::error!(
            "PRISM3D_SETTINGS_KEY_FILE holds a key other than the one saved AI provider keys were \
             sealed with. Restore that file; until then no new key is saved."
        );
        return Ok(None);
    }
    adopt(pool, &key).await.map(|()| Some(key))
}

async fn stored(pool: &PgPool) -> Result<Option<Vec<u8>>, sqlx::Error> {
    sqlx::query_scalar("select sealed from ai_settings_key_check")
        .fetch_optional(pool)
        .await
}

async fn keys_saved(pool: &PgPool) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar("select exists (select 1 from ai_providers where sealed_key is not null)")
        .fetch_one(pool)
        .await
}

async fn adopt(pool: &PgPool, key: &SettingsKey) -> Result<(), sqlx::Error> {
    let sealed = key
        .seal_check()
        .ok_or_else(|| sqlx::Error::Protocol("sealing the settings key check failed".into()))?;
    sqlx::query(
        "insert into ai_settings_key_check (sealed) values ($1) \
         on conflict (only_row) do update set sealed = excluded.sealed",
    )
    .bind(sealed)
    .execute(pool)
    .await?;
    Ok(())
}
