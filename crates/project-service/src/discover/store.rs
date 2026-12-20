//! A profile's Discover preferences and provider connections.

use sqlx::PgPool;
use sqlx::types::Json;
use uuid::Uuid;

use super::communities::Entry;

pub const KEY_REFUSED: &str = "The provider rejected the saved API key.";

#[derive(sqlx::FromRow)]
pub struct Connection {
    pub provider: String,
    pub provider_revision: i64,
    pub credential: Option<Vec<u8>>,
    pub checked_at: Option<i64>,
    pub connection_error: Option<String>,
}

impl Connection {
    pub fn key_refused(&self) -> bool {
        self.connection_error.as_deref() == Some(KEY_REFUSED)
    }
}

/// Only a read for an actual request allocates an attempt number.
#[derive(sqlx::FromRow)]
pub struct Observation {
    pub credential: Vec<u8>,
    provider_revision: i64,
    attempt: i64,
}

#[derive(sqlx::FromRow)]
pub struct SearxngSelection {
    pub engines: Vec<String>,
    pub revision: Uuid,
}

pub async fn searxng_selection(
    pool: &PgPool,
    profile: Uuid,
) -> Result<Option<SearxngSelection>, sqlx::Error> {
    sqlx::query_as("select engines, revision from discover_searxng where profile_id = $1")
        .bind(profile)
        .fetch_optional(pool)
        .await
}

/// Keep the revision for an identical set, including concurrent saves of that set.
pub async fn save_searxng_selection(
    pool: &PgPool,
    profile: Uuid,
    engines: &[String],
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "insert into discover_searxng (profile_id, engines, revision) values ($1, $2, $3)
         on conflict (profile_id) do update
         set engines = excluded.engines, revision = excluded.revision
         where discover_searxng.engines is distinct from excluded.engines",
    )
    .bind(profile)
    .bind(engines)
    .bind(Uuid::new_v4())
    .execute(pool)
    .await?;
    Ok(())
}

#[derive(Default, sqlx::FromRow)]
pub struct Preferences {
    pub communities: Json<Vec<Entry>>,
    pub default_provider: Option<String>,
}

pub async fn preferences(pool: &PgPool, profile: Uuid) -> Result<Preferences, sqlx::Error> {
    sqlx::query_as(
        "select communities, default_provider from discover_settings where profile_id = $1",
    )
    .bind(profile)
    .fetch_optional(pool)
    .await
    .map(Option::unwrap_or_default)
}

pub async fn communities(pool: &PgPool, profile: Uuid) -> Result<Vec<Entry>, sqlx::Error> {
    Ok(preferences(pool, profile).await?.communities.0)
}

pub async fn set_default_provider(
    pool: &PgPool,
    profile: Uuid,
    provider: Option<&str>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "insert into discover_settings (profile_id, default_provider) values ($1, $2)
         on conflict (profile_id) do update set default_provider = excluded.default_provider",
    )
    .bind(profile)
    .bind(provider)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn connections(pool: &PgPool, profile: Uuid) -> Result<Vec<Connection>, sqlx::Error> {
    sqlx::query_as(
        "select provider, provider_revision, credential, connection_error,
                floor(extract(epoch from checked_at))::bigint as checked_at
         from discover_credentials where profile_id = $1",
    )
    .bind(profile)
    .fetch_all(pool)
    .await
}

pub enum KeyUse {
    Search,
    Test,
}

pub async fn read_for_check(
    pool: &PgPool,
    profile: Uuid,
    provider: &str,
    purpose: KeyUse,
) -> Result<Option<Observation>, sqlx::Error> {
    // A person explicitly testing a saved key can recheck a previous refusal.
    sqlx::query_as(
        "select credential, provider_revision, nextval('discover_check_attempt') as attempt
         from discover_credentials where profile_id = $1 and provider = $2
         and credential is not null and ($3 or connection_error is distinct from $4)",
    )
    .bind(profile)
    .bind(provider)
    .bind(matches!(purpose, KeyUse::Test))
    .bind(KEY_REFUSED)
    .fetch_optional(pool)
    .await
}

pub async fn provider_revision(
    pool: &PgPool,
    profile: Uuid,
    provider: &str,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "select provider_revision from discover_credentials where profile_id = $1 and provider = $2",
    )
    .bind(profile)
    .bind(provider)
    .fetch_optional(pool)
    .await
    .map(Option::unwrap_or_default)
}

/// Keep a revision even on removal so an in-flight verification cannot resurrect the key.
pub async fn replace_provider(
    pool: &PgPool,
    profile: Uuid,
    provider: &str,
    revision: i64,
    credential: Option<Vec<u8>>,
) -> Result<bool, sqlx::Error> {
    let mut tx = pool.begin().await?;
    if revision == 0 {
        sqlx::query(
            "insert into discover_credentials (profile_id, provider) values ($1, $2)
             on conflict do nothing",
        )
        .bind(profile)
        .bind(provider)
        .execute(&mut *tx)
        .await?;
    }
    let result = sqlx::query(
        "update discover_credentials set credential = $4, provider_revision = provider_revision + 1,
             checked_at = case when $4::bytea is not null then clock_timestamp() end,
             last_check_attempt = null, connection_error = null
         where profile_id = $1 and provider = $2 and provider_revision = $3",
    )
    .bind(profile)
    .bind(provider)
    .bind(revision)
    .bind(credential)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(result.rows_affected() == 1)
}

/// Ignore an older result if a newer check completed or the credential changed.
pub async fn record_check(
    pool: &PgPool,
    profile: Uuid,
    provider: &str,
    saved: &Observation,
    reason: Option<&'static str>,
) -> Result<bool, sqlx::Error> {
    let result = sqlx::query(
        "update discover_credentials set last_check_attempt = $4,
             checked_at = clock_timestamp(), connection_error = $5
         where profile_id = $1 and provider = $2 and provider_revision = $3
           and (last_check_attempt is null or last_check_attempt < $4)",
    )
    .bind(profile)
    .bind(provider)
    .bind(saved.provider_revision)
    .bind(saved.attempt)
    .bind(reason)
    .execute(pool)
    .await?;
    Ok(result.rows_affected() == 1)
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
