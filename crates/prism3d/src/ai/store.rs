//! The saved AI providers: the server default and each profile's own (ADR 0027).

use sqlx::PgPool;
use sqlx::types::chrono::DateTime;
use sqlx::types::chrono::Utc;
use uuid::Uuid;

use super::provider::Kind;

/// Whose provider: the server default, or one profile's own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    Server,
    Profile(Uuid),
}

impl Scope {
    fn profile(self) -> Option<Uuid> {
        match self {
            Self::Server => None,
            Self::Profile(profile) => Some(profile),
        }
    }
}

/// A provider as it is kept.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Saved {
    pub kind: Kind,
    pub model: String,
    pub address: Option<String>,
    pub confirmed_host: Option<String>,
    pub sealed_key: Option<Vec<u8>>,
    pub updated_at: DateTime<Utc>,
}

/// What a save writes.
pub struct Writing<'a> {
    pub kind: Kind,
    pub model: &'a str,
    pub address: Option<&'a str>,
    pub confirmed_host: Option<&'a str>,
    pub sealed_key: Option<&'a [u8]>,
}

pub async fn read(pool: &PgPool, scope: Scope) -> Result<Option<Saved>, sqlx::Error> {
    sqlx::query_as(
        "select kind, model, address, confirmed_host, sealed_key, updated_at from ai_providers \
         where profile_id is not distinct from $1",
    )
    .bind(scope.profile())
    .fetch_optional(pool)
    .await
}

/// An upsert into one scope; each scope has its own unique index, so its own conflict target.
macro_rules! upsert {
    ($target:literal) => {
        concat!(
            "insert into ai_providers (id, profile_id, kind, model, address, confirmed_host, ",
            "sealed_key) values ($1, $2, $3, $4, $5, $6, $7) on conflict ",
            $target,
            " do update set kind = excluded.kind, model = excluded.model, ",
            "address = excluded.address, confirmed_host = excluded.confirmed_host, ",
            "sealed_key = excluded.sealed_key, updated_at = now()"
        )
    };
}

/// Saves the provider for `scope`, in place of any it had.
pub async fn save(pool: &PgPool, scope: Scope, writing: &Writing<'_>) -> Result<(), sqlx::Error> {
    let statement = match scope {
        Scope::Server => upsert!("((profile_id is null)) where profile_id is null"),
        Scope::Profile(_) => upsert!("(profile_id) where profile_id is not null"),
    };
    sqlx::query(statement)
        .bind(Uuid::new_v4())
        .bind(scope.profile())
        .bind(writing.kind)
        .bind(writing.model)
        .bind(writing.address)
        .bind(writing.confirmed_host)
        .bind(writing.sealed_key)
        .execute(pool)
        .await?;
    Ok(())
}

/// Removes the provider for `scope`; a profile then follows the server default.
pub async fn remove(pool: &PgPool, scope: Scope) -> Result<bool, sqlx::Error> {
    let removed = sqlx::query("delete from ai_providers where profile_id is not distinct from $1")
        .bind(scope.profile())
        .execute(pool)
        .await?;
    Ok(removed.rows_affected() > 0)
}
