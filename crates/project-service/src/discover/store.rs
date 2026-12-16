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

pub async fn save_provider(
    pool: &PgPool,
    profile: Uuid,
    provider: &str,
    credential: Vec<u8>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "insert into discover_settings (profile_id, provider, credential) values ($1, $2, $3)
         on conflict (profile_id) do update
         set provider = excluded.provider, credential = excluded.credential",
    )
    .bind(profile)
    .bind(provider)
    .bind(credential)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn remove_provider(pool: &PgPool, profile: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query(
        "update discover_settings set provider = null, credential = null where profile_id = $1",
    )
    .bind(profile)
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
