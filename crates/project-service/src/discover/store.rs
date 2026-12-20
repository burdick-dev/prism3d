//! A profile's community list and independently managed hosted search keys.

use sqlx::PgPool;
use sqlx::types::Json;
use uuid::Uuid;

use super::communities::Entry;

#[derive(sqlx::FromRow)]
pub struct Connection {
    pub provider: String,
    pub credential: Vec<u8>,
    pub checked_at: Option<i64>,
}

pub async fn communities(pool: &PgPool, profile: Uuid) -> Result<Vec<Entry>, sqlx::Error> {
    let result = sqlx::query_scalar::<_, Json<Vec<Entry>>>(
        "select communities from discover_settings where profile_id = $1",
    )
    .bind(profile)
    .fetch_optional(pool)
    .await?;
    Ok(result.unwrap_or_default().0)
}

pub async fn connections(pool: &PgPool, profile: Uuid) -> Result<Vec<Connection>, sqlx::Error> {
    sqlx::query_as(
        "select provider, credential, floor(extract(epoch from checked_at))::bigint as checked_at
         from discover_credentials where profile_id = $1",
    )
    .bind(profile)
    .fetch_all(pool)
    .await
}

pub async fn credential(
    pool: &PgPool,
    profile: Uuid,
    provider: &str,
) -> Result<Option<Vec<u8>>, sqlx::Error> {
    sqlx::query_scalar(
        "select credential from discover_credentials where profile_id = $1 and provider = $2",
    )
    .bind(profile)
    .bind(provider)
    .fetch_optional(pool)
    .await
}

pub async fn save_provider(
    pool: &PgPool,
    profile: Uuid,
    provider: &str,
    credential: Vec<u8>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "insert into discover_credentials (profile_id, provider, credential, checked_at)
         values ($1, $2, $3, now()) on conflict (profile_id, provider)
         do update set credential = excluded.credential, checked_at = excluded.checked_at",
    )
    .bind(profile)
    .bind(provider)
    .bind(credential)
    .execute(pool)
    .await?;
    Ok(())
}

/// A late test must not mark a replacement key as checked.
pub async fn checked(
    pool: &PgPool,
    profile: Uuid,
    provider: &str,
    sealed: &[u8],
) -> Result<bool, sqlx::Error> {
    let updated = sqlx::query(
        "update discover_credentials set checked_at = now()
         where profile_id = $1 and provider = $2 and credential = $3",
    )
    .bind(profile)
    .bind(provider)
    .bind(sealed)
    .execute(pool)
    .await?;
    Ok(updated.rows_affected() == 1)
}

pub async fn remove_provider(
    pool: &PgPool,
    profile: Uuid,
    provider: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query("delete from discover_credentials where profile_id = $1 and provider = $2")
        .bind(profile)
        .bind(provider)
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
