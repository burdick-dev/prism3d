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
}

pub async fn read(pool: &PgPool, profile: Uuid) -> Result<Saved, sqlx::Error> {
    sqlx::query_as(
        "select provider, credential, communities from discover_settings where profile_id = $1",
    )
    .bind(profile)
    .fetch_optional(pool)
    .await
    .map(Option::unwrap_or_default)
}

/// Preserve an omitted credential only if the same provider still has a key.
pub async fn save(
    pool: &PgPool,
    profile: Uuid,
    provider: Option<&str>,
    credential: Option<Vec<u8>>,
    communities: Vec<Entry>,
) -> Result<bool, sqlx::Error> {
    let mut tx = pool.begin().await?;
    sqlx::query("insert into discover_settings (profile_id) values ($1) on conflict do nothing")
        .bind(profile)
        .execute(&mut *tx)
        .await?;
    let updated = sqlx::query(
        "update discover_settings set
             credential = case when $2 is null then null else coalesce($3, credential) end,
             provider = $2, communities = $4
         where profile_id = $1
           and ($2 is null or $3 is not null or (provider = $2 and credential is not null))",
    )
    .bind(profile)
    .bind(provider)
    .bind(credential)
    .bind(Json(communities))
    .execute(&mut *tx)
    .await?
    .rows_affected()
        == 1;
    tx.commit().await?;
    Ok(updated)
}
