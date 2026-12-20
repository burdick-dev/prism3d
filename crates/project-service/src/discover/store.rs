//! The one row of Discover settings owned by each profile.

use sqlx::PgPool;
use sqlx::types::Json;
use uuid::Uuid;

use super::communities::Entry;

#[derive(Default, sqlx::FromRow)]
pub struct Saved {
    pub provider: Option<String>,
    pub credential: Option<Vec<u8>>,
    pub communities: Json<Vec<Entry>>,
    pub checked_at: Option<String>,
    pub connection_error: Option<String>,
    pub provider_revision: i64,
    attempt: Option<i64>,
}

pub async fn read(pool: &PgPool, profile: Uuid) -> Result<Saved, sqlx::Error> {
    read_settings(pool, profile, false).await
}

/// Order observations by when they start, before calling the provider.
pub async fn read_for_check(pool: &PgPool, profile: Uuid) -> Result<Saved, sqlx::Error> {
    read_settings(pool, profile, true).await
}

async fn read_settings(pool: &PgPool, profile: Uuid, check: bool) -> Result<Saved, sqlx::Error> {
    sqlx::query_as(
        "select provider, credential, communities, provider_revision, connection_error,
                to_char(checked_at at time zone 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.US\"Z\"') as checked_at,
                case when $2 and credential is not null then nextval('discover_check_attempt') end as attempt
         from discover_settings where profile_id = $1",
    )
    .bind(profile)
    .bind(check)
    .fetch_optional(pool)
    .await
    .map(Option::unwrap_or_default)
}

pub async fn provider_revision(pool: &PgPool, profile: Uuid) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("select provider_revision from discover_settings where profile_id = $1")
        .bind(profile)
        .fetch_optional(pool)
        .await
        .map(Option::unwrap_or_default)
}

/// Commit a verified candidate only if the connection wasn't changed during verification.
pub async fn save_provider(
    pool: &PgPool,
    profile: Uuid,
    provider: &str,
    credential: Vec<u8>,
    revision: i64,
) -> Result<bool, sqlx::Error> {
    let result = sqlx::query(
        "insert into discover_settings (profile_id, provider, credential, provider_revision, checked_at)
         values ($1, $2, $3, $4::bigint + 1, clock_timestamp())
         on conflict (profile_id) do update
         set provider = excluded.provider, credential = excluded.credential,
             provider_revision = excluded.provider_revision, checked_at = excluded.checked_at,
             last_check_attempt = null, connection_error = null
         where discover_settings.provider_revision = $4",
    )
    .bind(profile)
    .bind(provider)
    .bind(credential)
    .bind(revision)
    .execute(pool)
    .await?;
    Ok(result.rows_affected() != 0)
}

/// Clear the confirmed revision without touching communities or any newer connection.
pub async fn remove_provider(
    pool: &PgPool,
    profile: Uuid,
    revision: i64,
) -> Result<bool, sqlx::Error> {
    let mut tx = pool.begin().await?;
    if revision == 0 {
        // Even without a settings row, bump revision zero to cancel a first verification in flight.
        sqlx::query(
            "insert into discover_settings (profile_id) values ($1) on conflict do nothing",
        )
        .bind(profile)
        .execute(&mut *tx)
        .await?;
    }
    let result = sqlx::query(
        "update discover_settings set provider = null, credential = null,
             provider_revision = provider_revision + 1,
             last_check_attempt = null, checked_at = null, connection_error = null
         where profile_id = $1 and provider_revision = $2",
    )
    .bind(profile)
    .bind(revision)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(result.rows_affected() != 0)
}

/// Apply to the same saved connection and never overwrite a newer completed check.
pub async fn record_check(
    pool: &PgPool,
    profile: Uuid,
    saved: &Saved,
    reason: Option<&'static str>,
) -> Result<(), sqlx::Error> {
    let Some(attempt) = saved.attempt else {
        return Ok(());
    };
    sqlx::query(
        "update discover_settings set last_check_attempt = $3, checked_at = clock_timestamp(),
             connection_error = $4
         where profile_id = $1 and provider_revision = $2
           and (last_check_attempt is null or last_check_attempt < $3)",
    )
    .bind(profile)
    .bind(saved.provider_revision)
    .bind(attempt)
    .bind(reason)
    .execute(pool)
    .await?;
    Ok(())
}

/// Transform the latest list while holding its row lock. Provider edits never write the list.
pub async fn edit_communities(
    pool: &PgPool,
    profile: Uuid,
    edit: impl FnOnce(&mut Vec<Entry>) -> bool,
) -> Result<bool, sqlx::Error> {
    let mut tx = pool.begin().await?;
    sqlx::query("insert into discover_settings (profile_id) values ($1) on conflict do nothing")
        .bind(profile)
        .execute(&mut *tx)
        .await?;
    let Json(mut communities) = sqlx::query_scalar::<_, Json<Vec<Entry>>>(
        "select communities from discover_settings where profile_id = $1 for update",
    )
    .bind(profile)
    .fetch_one(&mut *tx)
    .await?;
    if !edit(&mut communities) {
        tx.rollback().await?;
        return Ok(false);
    }
    sqlx::query("update discover_settings set communities = $2 where profile_id = $1")
        .bind(profile)
        .bind(Json(communities))
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(true)
}
