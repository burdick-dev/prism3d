//! A sign-in and the resulting grant belong to the same signed-in profile.
//! The selected connection, name and revision are sealed before leaving Prism3D.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::{PgExecutor, PgPool};
use uuid::Uuid;

use super::{Accounts, Action, STALE, current};
use crate::error::{ApiError, ApiResult, internal};
use crate::prusa::{ATTEMPT_LIFETIME, Grant, Pending};

#[derive(Deserialize, Serialize, Clone, Copy)]
#[serde(rename_all = "snake_case")]
pub(in crate::prusa) enum Destination {
    General,
    Library,
    Printers,
}

#[derive(Deserialize, Serialize)]
struct Consent {
    verifier: String,
    destination: Destination,
    name: String,
    target: Option<Action>,
}

pub(in crate::prusa) struct Claimed {
    pub pending: Pending,
    pub destination: Destination,
    pub save: Save,
}

pub(in crate::prusa) struct Save {
    hash: [u8; 32],
    name: String,
    target: Option<Action>,
}

/// Reject foreign or stale IDs before contacting Prusa. Check again in the
/// short transaction that saves the attempt, in case registration took time.
pub(in crate::prusa) async fn require_target(
    db: impl PgExecutor<'_>,
    profile: Uuid,
    action: Action,
) -> ApiResult<()> {
    sqlx::query(
        "select id from prusa_accounts
         where profile_id = $1 and id = $2 and revision = $3 for share",
    )
    .bind(profile)
    .bind(action.id)
    .bind(action.revision)
    .fetch_optional(db)
    .await
    .map_err(internal("check Prusa replacement"))?
    .ok_or(STALE)?;
    Ok(())
}

impl Accounts<'_> {
    pub async fn begin(
        &self,
        name: String,
        target: Option<Action>,
        destination: Destination,
    ) -> ApiResult<url::Url> {
        let (url, pending) = self.app.begin(self.profile);
        let hash = Sha256::digest(pending.state.as_bytes());
        let context = self.context("attempt", &hash);
        let sealed = self.seal(
            &context,
            Consent {
                verifier: pending.verifier,
                name,
                target,
                destination,
            },
        )?;
        let mut tx = self.write().await?;
        if let Some(action) = target {
            require_target(&mut *tx, self.profile, action).await?;
        }
        sqlx::query(
            "insert into prusa_sign_ins
                (profile_id, replacing, attempt_hash, sealed_attempt, attempt_until)
             values ($1, $2, $3, $4, now() + interval '10 minutes')
             on conflict (profile_id) do update set replacing = excluded.replacing,
                attempt_hash = excluded.attempt_hash, sealed_attempt = excluded.sealed_attempt,
                attempt_until = excluded.attempt_until",
        )
        .bind(self.profile)
        .bind(target.map(|t| t.id))
        .bind(&hash[..])
        .bind(sealed)
        .execute(&mut *tx)
        .await
        .map_err(internal("start Prusa sign-in"))?;
        tx.commit()
            .await
            .map_err(internal("commit Prusa sign-in"))?;
        Ok(url)
    }

    /// Remove the verifier before exchange. Keep the digest until installation
    /// so a cancellation or a newer sign-in wins, even during a provider call.
    pub async fn claim(&self, state: String) -> ApiResult<Claimed> {
        let hash = Sha256::digest(state.as_bytes());
        let sealed: Vec<u8> = sqlx::query_scalar(
            "with pending as (
                select profile_id, sealed_attempt from prusa_sign_ins
                where profile_id = $1 and attempt_hash = $2 and attempt_until > now()
                  and sealed_attempt is not null for update
             )
             update prusa_sign_ins a set sealed_attempt = null from pending p
             where a.profile_id = p.profile_id returning p.sealed_attempt",
        )
        .bind(self.profile)
        .bind(&hash[..])
        .fetch_optional(self.pool)
        .await
        .map_err(internal("claim Prusa sign-in"))?
        .ok_or(STALE)?;
        let bytes = self
            .key
            .open_bytes(&self.context("attempt", &hash), &sealed)
            .ok_or(STALE)?;
        let consent: Consent = serde_json::from_slice(&bytes).map_err(|_malformed| STALE)?;
        Ok(Claimed {
            pending: Pending {
                registration: self.app.clone(),
                profile: self.profile,
                state,
                verifier: consent.verifier,
                // SQL enforces the original deadline on both claim and save.
                deadline: tokio::time::Instant::now() + ATTEMPT_LIFETIME,
            },
            destination: consent.destination,
            save: Save {
                hash: hash.into(),
                name: consent.name,
                target: consent.target,
            },
        })
    }

    pub async fn install(&self, attempt: Save, grant: Grant, subject: [u8; 32]) -> ApiResult<Uuid> {
        if grant.profile != self.profile {
            return Err(STALE);
        }
        let id = attempt.target.map_or_else(Uuid::new_v4, |t| t.id);
        let revision = Uuid::new_v4();
        let context = self.grant_context(id, revision, &subject);
        let sealed = self.seal(&context, grant.tokens)?;
        let mut tx = self.write().await?;
        // Lock the connection before the attempt, as in begin and disconnect.
        if let Some(action) = attempt.target {
            sqlx::query("select id from prusa_accounts where profile_id = $1 and id = $2 and revision = $3 for update")
                .bind(self.profile)
                .bind(id)
                .bind(action.revision)
                .fetch_optional(&mut *tx)
                .await
                .map_err(internal("lock Prusa replacement"))?
                .ok_or(STALE)?;
            // A different identity must select and prove its own printers.
            // A failed replacement rolls this deletion back with the grant.
            sqlx::query(
                "delete from prusa_printers p using prusa_accounts a
                 where p.profile_id = $1 and p.account_id = $2
                   and a.profile_id = p.profile_id and a.id = p.account_id
                   and a.subject_hash <> $3",
            )
            .bind(self.profile)
            .bind(id)
            .bind(&subject[..])
            .execute(&mut *tx)
            .await
            .map_err(internal("clear replaced Prusa bindings"))?;
        }
        let claimed = sqlx::query(
            "delete from prusa_sign_ins where profile_id = $1 and attempt_hash = $2
             and attempt_until > now() and sealed_attempt is null",
        )
        .bind(self.profile)
        .bind(&attempt.hash[..])
        .execute(&mut *tx)
        .await
        .map_err(internal("complete Prusa sign-in"))?;
        current(claimed.rows_affected())?;
        let statement = if attempt.target.is_some() {
            "update prusa_accounts set name = $2, subject_hash = $3, revision = $4,
             sealed_grant = $5, checked_at = now(), check_id = null, check_until = null, verified_check = null,
             poll_retry_at = case when subject_hash = $3 then poll_retry_at end,
             poll_failures = case when subject_hash = $3 then poll_failures else 0 end
             where profile_id = $6 and id = $1"
        } else {
            "insert into prusa_accounts (id, name, subject_hash, revision, sealed_grant, profile_id)
             values ($1, $2, $3, $4, $5, $6)"
        };
        sqlx::query(statement)
            .bind(id)
            .bind(&attempt.name)
            .bind(&subject[..])
            .bind(revision)
            .bind(sealed)
            .bind(self.profile)
            .execute(&mut *tx)
            .await
            .map_err(save_error)?;
        tx.commit()
            .await
            .map_err(internal("commit Prusa account"))?;
        Ok(id)
    }
}

fn save_error(error: sqlx::Error) -> ApiError {
    if error
        .as_database_error()
        .is_some_and(|e| e.is_unique_violation())
    {
        return ApiError::CodedConflict {
            code: "prusa_duplicate",
            reason: "This name or Prusa account is already connected in your profile.",
        };
    }
    ApiError::internal("save Prusa account", "database write failed")
}

pub(in crate::prusa) async fn cancel(pool: &PgPool, profile: Uuid, state: &str) -> ApiResult<()> {
    let result =
        sqlx::query("delete from prusa_sign_ins where profile_id = $1 and attempt_hash = $2")
            .bind(profile)
            .bind(&Sha256::digest(state.as_bytes())[..])
            .execute(pool)
            .await
            .map_err(internal("cancel Prusa"))?;
    current(result.rows_affected())
}
