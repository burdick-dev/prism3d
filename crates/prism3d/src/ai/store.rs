//! The saved AI providers: the server default and each profile's own (ADR 0027).

use sqlx::PgPool;
use sqlx::types::chrono::DateTime;
use sqlx::types::chrono::Utc;
use uuid::Uuid;

use super::key_check::still_current;
use super::provider::Kind;
use super::vault::SettingsKey;

/// Whose provider: the server default, or one profile's own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    Server,
    Profile(Uuid),
}

impl Scope {
    pub fn of(profile: Option<Uuid>) -> Self {
        profile.map_or(Self::Server, Self::Profile)
    }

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
    /// The settings key a new key was sealed with.
    pub sealed_by: Option<&'a SettingsKey>,
}

/// How a save ended. Nothing is written unless it is `Saved`.
#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Saved,
    /// A native provider would be left without a key.
    KeyNeeded,
    /// The new key was sealed with a settings key other than the one the database names.
    KeyMismatch,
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

/// Saves the provider for `scope`, in place of any it had. Without a new key, the key it has stays
/// for the same kind of provider at the same address. Saves to one scope wait for each other, even
/// where it has no row yet, so a key another save puts in meanwhile is never undone.
pub async fn save(
    pool: &PgPool,
    scope: Scope,
    writing: &Writing<'_>,
) -> Result<Outcome, sqlx::Error> {
    let mut change = pool.begin().await?;
    lock(&mut change, scope).await?;
    let sealed = match writing.sealed_key {
        Some(new) => Some(new.to_vec()),
        None => current_key(&mut change, scope, writing).await?,
    };
    let outcome = outcome(&mut change, writing, sealed.as_deref()).await?;
    if outcome == Outcome::Saved {
        upsert(&mut change, scope, writing, sealed).await?;
        change.commit().await?;
    }
    Ok(outcome)
}

/// Waits for, then holds until this save ends, the scope's lock.
async fn lock(change: &mut sqlx::PgConnection, scope: Scope) -> Result<(), sqlx::Error> {
    sqlx::query(SCOPE_LOCK)
        .bind(scope.profile())
        .execute(change)
        .await?;
    Ok(())
}

const SCOPE_LOCK: &str = "select pg_advisory_xact_lock(hashtext('prism3d.ai_providers'), \
                              hashtext(coalesce($1::text, 'server')))";

async fn outcome(
    change: &mut sqlx::PgConnection,
    writing: &Writing<'_>,
    sealed: Option<&[u8]>,
) -> Result<Outcome, sqlx::Error> {
    if writing.kind.native() && sealed.is_none() {
        return Ok(Outcome::KeyNeeded);
    }
    match writing.sealed_by {
        Some(key) if !still_current(change, key).await? => Ok(Outcome::KeyMismatch),
        _ => Ok(Outcome::Saved),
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
