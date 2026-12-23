//! At most one current grant and one short-lived authorization per profile and service.
use sqlx::PgPool;
use uuid::Uuid;

use super::SERVICE;

#[derive(sqlx::FromRow)]
pub(super) struct Saved {
    pub revision: Uuid,
    pub credential: Option<Vec<u8>>,
    pub checked_at: i64,
}

pub(super) async fn read(pool: &PgPool, profile: Uuid) -> Result<Option<Saved>, sqlx::Error> {
    sqlx::query_as(
        "select revision, floor(extract(epoch from checked_at))::bigint as checked_at,
                case when expires_at > extract(epoch from now()) then credential end as credential
         from community_accounts where profile_id = $1 and service = $2 and revision is not null",
    )
    .bind(profile)
    .bind(SERVICE)
    .fetch_optional(pool)
    .await
}

pub(super) async fn begin(
    pool: &PgPool,
    profile: Uuid,
    revision: Option<Uuid>,
    hash: &[u8],
) -> Result<bool, sqlx::Error> {
    let mut tx = pool.begin().await?;
    if revision.is_none() {
        sqlx::query(
            "insert into community_accounts (profile_id,service) values ($1,$2) on conflict do nothing",
        )
        .bind(profile)
        .bind(SERVICE)
        .execute(&mut *tx)
        .await?;
    }
    let result = sqlx::query(
        "update community_accounts set pending_hash = $4, pending_until = now() + interval '10 minutes',
             claimed = false
         where profile_id = $1 and service = $2 and revision is not distinct from $3",
    )
    .bind(profile)
    .bind(SERVICE)
    .bind(revision)
    .bind(hash)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(result.rows_affected() == 1)
}

/// Consume before exchange, including refusals. Never hold a row lock over network I/O.
pub(super) async fn claim(pool: &PgPool, profile: Uuid, hash: &[u8]) -> Result<bool, sqlx::Error> {
    let result = sqlx::query(
        "update community_accounts set claimed = true
         where profile_id = $1 and service = $2 and pending_hash = $3
           and not claimed and pending_until > now()",
    )
    .bind(profile)
    .bind(SERVICE)
    .bind(hash)
    .execute(pool)
    .await?;
    Ok(result.rows_affected() == 1)
}

/// A later consent or disconnect invalidates an exchange even after it started.
pub(super) async fn install(
    pool: &PgPool,
    profile: Uuid,
    hash: &[u8],
    revision: Uuid,
    credential: Vec<u8>,
    expires_at: i64,
) -> Result<bool, sqlx::Error> {
    let result = sqlx::query(
        "update community_accounts set revision = $4, credential = $5, expires_at = $6,
             checked_at = now(), pending_hash = null, pending_until = null, claimed = false
         where profile_id = $1 and service = $2 and pending_hash = $3 and claimed
           and pending_until > now() and $6::bigint > extract(epoch from now())",
    )
    .bind(profile)
    .bind(SERVICE)
    .bind(hash)
    .bind(revision)
    .bind(credential)
    .bind(expires_at)
    .execute(pool)
    .await?;
    Ok(result.rows_affected() == 1)
}

/// A rejected grant is forgotten, but its status remains available for reconnect.
/// An older success can never revive it or certify a replacement.
pub(super) async fn checked(
    pool: &PgPool,
    profile: Uuid,
    revision: Uuid,
    expiry: Option<i64>,
) -> Result<bool, sqlx::Error> {
    let result = sqlx::query(
        "update community_accounts set checked_at = now(),
             credential = case when $4::bigint is not null then credential end,
             expires_at = case when $4::bigint is not null then least(expires_at, $4) end
         where profile_id = $1 and service = $2 and revision = $3 and credential is not null",
    )
    .bind(profile)
    .bind(SERVICE)
    .bind(revision)
    .bind(expiry)
    .execute(pool)
    .await?;
    Ok(result.rows_affected() == 1)
}

pub(super) async fn disconnect(
    pool: &PgPool,
    profile: Uuid,
    revision: Uuid,
) -> Result<bool, sqlx::Error> {
    let result = sqlx::query(
        "delete from community_accounts where profile_id = $1 and service = $2 and revision = $3",
    )
    .bind(profile)
    .bind(SERVICE)
    .bind(revision)
    .execute(pool)
    .await?;
    Ok(result.rows_affected() == 1)
}
