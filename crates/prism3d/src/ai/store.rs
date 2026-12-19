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
    /// Without a new key: the saved key the provider was checked with, which must still be the
    /// one kept.
    pub checked_key: Option<&'a [u8]>,
}

/// How a save ended.
#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Saved,
    /// A native provider would be left without a key.
    KeyNeeded,
    /// The key kept is not the one the provider was checked with: another save changed it.
    Changed,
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

/// An upsert into one scope; each scope has its own unique index, so its own conflict target. A
/// save without a new key (`$8`) keeps the key of the row it updates when that row is still for the
/// same kind and address, even one another save made after this one looked.
macro_rules! upsert {
    ($target:literal) => {
        concat!(
            "insert into ai_providers (id, profile_id, kind, model, address, confirmed_host, ",
            "sealed_key) values ($1, $2, $3, $4, $5, $6, $7) on conflict ",
            $target,
            " do update set kind = excluded.kind, model = excluded.model, ",
            "address = excluded.address, confirmed_host = excluded.confirmed_host, ",
            "sealed_key = case when $8 and ai_providers.kind = excluded.kind ",
            "and ai_providers.address is not distinct from excluded.address ",
            "then ai_providers.sealed_key else excluded.sealed_key end, updated_at = now()"
        )
    };
}

/// Saves the provider for `scope`, in place of any it had. Without a new key, the key it has stays
/// for the same kind of provider at the same address, if it is the key the provider was checked
/// with. Its row is locked from reading that key to writing, so a key another save puts in
/// meanwhile is never undone. Nothing is saved unless the outcome is `Saved`.
pub async fn save(
    pool: &PgPool,
    scope: Scope,
    writing: &Writing<'_>,
) -> Result<Outcome, sqlx::Error> {
    let mut change = pool.begin().await?;
    let sealed = match writing.sealed_key {
        Some(new) => Some(new.to_vec()),
        None => current_key(&mut change, scope, writing).await?,
    };
    let outcome = outcome(writing, sealed.as_deref());
    if outcome == Outcome::Saved {
        upsert(&mut change, scope, writing, sealed).await?;
        change.commit().await?;
    }
    Ok(outcome)
}

fn outcome(writing: &Writing<'_>, sealed: Option<&[u8]>) -> Outcome {
    if writing.sealed_key.is_none() && sealed != writing.checked_key {
        Outcome::Changed
    } else if writing.kind.native() && sealed.is_none() {
        Outcome::KeyNeeded
    } else {
        Outcome::Saved
    }
}

async fn upsert(
    change: &mut sqlx::PgConnection,
    scope: Scope,
    writing: &Writing<'_>,
    sealed: Option<Vec<u8>>,
) -> Result<(), sqlx::Error> {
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
        .bind(sealed)
        .bind(writing.sealed_key.is_none())
        .execute(change)
        .await?;
    Ok(())
}

/// The scope's row, locked, and its key if it is for the kind and address being saved.
async fn current_key(
    change: &mut sqlx::PgConnection,
    scope: Scope,
    writing: &Writing<'_>,
) -> Result<Option<Vec<u8>>, sqlx::Error> {
    let current: Option<(Kind, Option<String>, Option<Vec<u8>>)> = sqlx::query_as(
        "select kind, address, sealed_key from ai_providers \
         where profile_id is not distinct from $1 for update",
    )
    .bind(scope.profile())
    .fetch_optional(change)
    .await?;
    Ok(current
        .filter(|(kind, address, _)| *kind == writing.kind && address.as_deref() == writing.address)
        .and_then(|(_, _, sealed)| sealed))
}

/// Removes the provider for `scope`; a profile then follows the server default.
pub async fn remove(pool: &PgPool, scope: Scope) -> Result<bool, sqlx::Error> {
    let removed = sqlx::query("delete from ai_providers where profile_id is not distinct from $1")
        .bind(scope.profile())
        .execute(pool)
        .await?;
    Ok(removed.rows_affected() > 0)
}
