//! Personal connections. Every read, write and sealed credential is scoped
//! to the session profile. No database lock spans a request to Prusa.

use serde::{Deserialize, Serialize};
use sqlx::types::chrono::{DateTime, Utc};
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use super::{Failure, Grant, Registration, Tokens};
use crate::SettingsKey;
use crate::ai::key_check;
use crate::error::{ApiError, ApiResult, internal};

mod camera;
mod consent;
mod edit;
pub(super) mod fleet;
mod local;
pub(super) use camera::PhotoTarget;
pub(super) use consent::{Destination, cancel, require_target};
pub(super) use edit::Edit;

pub(super) const STALE: ApiError = ApiError::Conflict("Prusa connection changed. Check again.");
pub(super) const NO_KEY: ApiError = ApiError::Unavailable("Restore the workshop settings key.");

/// Called with the settings key check locked. Do not adopt another key while
/// a grant needs the old one unless the operator explicitly requested recovery.
pub(crate) async fn approve_key_change(
    change: &mut sqlx::PgConnection,
    _key: &SettingsKey,
    replace: bool,
) -> Result<bool, sqlx::Error> {
    if !replace
        && sqlx::query_scalar::<_, bool>(
            "select exists (select 1 from prusa_accounts where sealed_grant is not null)",
        )
        .fetch_one(&mut *change)
        .await?
    {
        return Ok(false);
    }
    // Pending sign-ins are sealed with the old key too.
    sqlx::query("delete from prusa_sign_ins")
        .execute(&mut *change)
        .await?;
    sqlx::query("delete from prusa_accounts")
        .execute(change)
        .await?;
    Ok(true)
}

#[derive(Deserialize, Serialize, Clone, Copy)]
#[serde(deny_unknown_fields)]
pub(super) struct Action {
    pub id: Uuid,
    pub revision: Uuid,
}

#[derive(sqlx::FromRow)]
pub(super) struct Saved {
    pub id: Uuid,
    pub name: String,
    pub revision: Uuid,
    pub subject_hash: Vec<u8>,
    pub sealed_grant: Option<Vec<u8>>,
    pub checked_at: DateTime<Utc>,
    #[sqlx(default)]
    pub has_printers: bool,
    // Only the lease supplies this. The database clock before any provider
    // I/O is a conservative lower bound for every detail in this check.
    #[sqlx(default)]
    check_started_at: Option<DateTime<Utc>>,
}

pub(super) enum Check<'a> {
    Renewed,
    Verified,
    Polled,
    Photo,
    Failed(&'a Failure),
}

pub(super) struct Accounts<'a> {
    pub profile: Uuid,
    pub pool: &'a PgPool,
    pub key: &'a SettingsKey,
    pub app: &'a Registration,
}

pub(super) async fn list(pool: &PgPool, profile: Uuid) -> ApiResult<Vec<Saved>> {
    sqlx::query_as(
        "select id, name, revision, subject_hash, sealed_grant, checked_at,
          exists (select 1 from prusa_printers p where p.profile_id = a.profile_id
                  and p.account_id = a.id and p.verified_revision = a.revision) as has_printers
         from prusa_accounts a where profile_id = $1 order by lower(name)",
    )
    .bind(profile)
    .fetch_all(pool)
    .await
    .map_err(internal("list Prusa accounts"))
}

fn current(count: u64) -> ApiResult<()> {
    if count == 1 { Ok(()) } else { Err(STALE) }
}

impl Accounts<'_> {
    pub(super) async fn write(&self) -> ApiResult<Transaction<'_, Postgres>> {
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(internal("start Prusa save"))?;
        if !key_check::still_current(&mut tx, self.key)
            .await
            .map_err(internal("check settings key"))?
        {
            return Err(NO_KEY);
        }
        Ok(tx)
    }

    fn context(&self, purpose: &str, binding: &[u8]) -> Vec<u8> {
        let mut context = format!(
            "prism3d.prusa.profile.v1\0{purpose}\0{}\0{}\0{}\0{}\0",
            self.profile,
            self.app.transport.issuer(),
            self.app.client_id,
            self.app.redirect_uri,
        )
        .into_bytes();
        context.extend_from_slice(binding);
        context
    }

    fn grant_context(&self, id: Uuid, revision: Uuid, subject: &[u8]) -> Vec<u8> {
        let mut context = self.context("grant", id.as_bytes());
        context.extend_from_slice(revision.as_bytes());
        context.extend_from_slice(subject);
        context
    }

    fn seal(&self, context: &[u8], value: impl Serialize) -> ApiResult<Vec<u8>> {
        let bytes = serde_json::to_vec(&value).map_err(internal("encode Prusa credential"))?;
        self.key
            .seal_bytes(context, &bytes)
            .ok_or_else(|| ApiError::internal("seal Prusa credential", "encryption failed"))
    }

    pub fn open(&self, saved: &Saved) -> Option<Grant> {
        let context = self.grant_context(saved.id, saved.revision, &saved.subject_hash);
        let bytes = self
            .key
            .open_bytes(&context, saved.sealed_grant.as_deref()?)?;
        Some(Grant {
            registration: self.app.clone(),
            profile: self.profile,
            tokens: serde_json::from_slice(&bytes).ok()?,
        })
    }

    pub fn connected(&self, row: &Saved) -> bool {
        self.open(row).is_some_and(|g| {
            g.tokens.refresh_token.is_some() || g.tokens.expires > std::time::SystemTime::now()
        })
    }

    pub async fn checkout(&self, action: Action, check: Uuid) -> ApiResult<Saved> {
        self.lease(self.pool, action, check).await
    }

    async fn lease<'a>(
        &self,
        db: impl sqlx::Executor<'a, Database = Postgres>,
        action: Action,
        check: Uuid,
    ) -> ApiResult<Saved> {
        sqlx::query_as(
            "update prusa_accounts set check_id = $3, check_until = now() + interval '90 seconds'
             where profile_id = $4 and id = $1 and revision = $2 and sealed_grant is not null
               and (check_id is null or check_until < now())
             returning id, name, revision, subject_hash, sealed_grant, checked_at,
                       now() as check_started_at",
        )
        .bind(action.id)
        .bind(action.revision)
        .bind(check)
        .bind(self.profile)
        .fetch_optional(db)
        .await
        .map_err(internal("start Prusa check"))?
        .ok_or(STALE)
    }

    /// A long batch must stop issuing calls when consent changes, even
    /// though the final conditional write also discards stale responses.
    pub async fn active(&self, id: Uuid, check: Uuid) -> Result<(), super::Failure> {
        let active: bool = sqlx::query_scalar(
            "select exists (select 1 from prusa_accounts where profile_id = $1
             and id = $2 and check_id = $3 and check_until > now())",
        )
        .bind(self.profile)
        .bind(id)
        .bind(check)
        .fetch_one(self.pool)
        .await
        .map_err(|error| {
            tracing::error!(%error, "check Prusa lease failed");
            super::Failure::Unavailable
        })?;
        active.then_some(()).ok_or(super::Failure::Unavailable)
    }

    /// Save rotations even when the following identity check fails. A check
    /// started before a replacement or disconnect cannot restore the old grant.
    pub async fn checked(
        &self,
        saved: &Saved,
        check: Uuid,
        tokens: Option<&Tokens>,
        outcome: Check<'_>,
    ) -> ApiResult<Transaction<'_, Postgres>> {
        let context = self.grant_context(saved.id, saved.revision, &saved.subject_hash);
        let sealed = tokens.map(|t| self.seal(&context, t)).transpose()?;
        let mut tx = self.write().await?;
        let result = sqlx::query(
            "update prusa_accounts set sealed_grant = $4,
                check_id = case when $6 then check_id end,
                check_until = case when $6 then check_until end,
                checked_at = case when $5 then now() else checked_at end,
                verified_check = case when $5 then $3 end
             where profile_id = $7 and id = $1 and revision = $2 and check_id = $3
               and (not $8 or check_until > now())",
        )
        .bind(saved.id)
        .bind(saved.revision)
        .bind(check)
        .bind(sealed)
        .bind(matches!(outcome, Check::Verified | Check::Polled))
        .bind(matches!(outcome, Check::Renewed))
        .bind(self.profile)
        .bind(matches!(outcome, Check::Polled | Check::Photo))
        .execute(&mut *tx)
        .await
        .map_err(internal("save Prusa check"))?;
        current(result.rows_affected())?;
        if let Check::Failed(failure) = outcome {
            self.back_off(&mut tx, saved.id, failure).await?;
        }
        // Keep the account locked until the corresponding snapshots are
        // committed. Another viewer must never see a free lease and old due times.
        Ok(tx)
    }
}

pub(super) async fn commit(tx: Transaction<'_, Postgres>) -> ApiResult<()> {
    tx.commit().await.map_err(internal("commit Prusa check"))
}

pub(super) async fn disconnect(pool: &PgPool, profile: Uuid, action: Action) -> ApiResult<()> {
    let result = sqlx::query(
        "delete from prusa_accounts where profile_id = $1 and id = $2 and revision = $3",
    )
    .bind(profile)
    .bind(action.id)
    .bind(action.revision)
    .execute(pool)
    .await
    .map_err(internal("disconnect Prusa"))?;
    current(result.rows_affected())
}
