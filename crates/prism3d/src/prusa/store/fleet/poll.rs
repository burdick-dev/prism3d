//! Demand from multiple viewers competes for one short account lease. The
//! database clock, not a browser timer, decides which snapshots need a read.

use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use super::{Accounts, Action, Change, Key, PrinterPage, STALE};
use crate::error::{ApiError, ApiResult, internal};
use crate::prusa::discovery::printers::DetailTarget;
use crate::prusa::{Failure, store::Saved};

/// A stale check may be backing off or owned by another viewer.
#[derive(serde::Serialize, sqlx::FromRow)]
pub(super) struct Status {
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    stale: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    supplement_due: bool,
}

#[derive(sqlx::FromRow)]
struct Candidate {
    #[sqlx(flatten)]
    saved: Saved,
    ready: bool,
}

struct Binding {
    id: Uuid,
    key: Key,
    hardware: Option<Vec<u8>>,
}

pub(in crate::prusa) struct Batch(Vec<Binding>);

impl Accounts<'_> {
    pub async fn cancel_poll(&self, action: Action, check: Uuid) -> ApiResult<()> {
        sqlx::query(
            "update prusa_accounts set check_id = null, check_until = null
             where profile_id = $1 and id = $2 and revision = $3 and check_id = $4",
        )
        .bind(self.profile)
        .bind(action.id)
        .bind(action.revision)
        .bind(check)
        .execute(self.pool)
        .await
        .map_err(internal("release cancelled Prusa poll"))?;
        Ok(())
    }

    pub async fn poll_due(&self, action: Action, check: Uuid) -> ApiResult<Option<(Saved, Batch)>> {
        let mut tx = self.write().await?;
        let candidate = sqlx::query_as::<_, Candidate>(
            "select id, name, revision, subject_hash, sealed_grant, checked_at,
                    prusa_poll_ready(a) as ready
             from prusa_accounts a
             where profile_id = $1 and id = $2 and revision = $3 for update",
        )
        .bind(self.profile)
        .bind(action.id)
        .bind(action.revision)
        .fetch_optional(&mut *tx)
        .await
        .map_err(internal("lock Prusa poll"))?
        .filter(|row| self.connected(&row.saved))
        .ok_or(STALE)?;
        if !candidate.ready {
            return Ok(None);
        }
        // Read due times *after* taking the account lock, in a fresh statement
        // snapshot. A concurrent refresh may have committed while we waited.
        // Each provider request can take eight seconds. Leave headroom in
        // the 45-second detail budget and let older bindings go first.
        let due = sqlx::query_as(
            "select id, provider_id, nullif(organization_id, ''), hardware from prusa_poll_due
             where profile_id = $1 and account_id = $2 and verified_revision = $3
             order by checked_at, id limit 4",
        )
        .bind(self.profile)
        .bind(action.id)
        .bind(action.revision)
        .fetch_all(&mut *tx)
        .await
        .map_err(internal("select due Prusa bindings"))?;
        if due.is_empty() {
            return Ok(None);
        }
        let saved = self.lease(&mut *tx, action, check).await?;
        tx.commit().await.map_err(internal("claim Prusa poll"))?;
        let batch = due
            .into_iter()
            .map(|(id, provider, organization_id, hardware)| Binding {
                id,
                key: Key {
                    id: provider,
                    organization_id,
                },
                hardware,
            })
            .collect();
        Ok(Some((saved, Batch(batch))))
    }

    // An explicit check can also encounter throttling. Never shorten a
    // provider delay when another manual attempt fails during the cooldown.
    pub(in crate::prusa::store) async fn back_off(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        id: Uuid,
        failure: &Failure,
    ) -> ApiResult<()> {
        let minimum = match failure {
            Failure::Limited(seconds) => (*seconds).max(600),
            _ => 0,
        };
        sqlx::query(
            "update prusa_accounts
             set poll_retry_at = greatest(poll_retry_at, now() + interval '1 second' *
                 greatest($3::bigint, least(600, 60 << poll_failures))),
                 poll_failures = least(4, poll_failures + 1)
             where profile_id = $1 and id = $2",
        )
        .bind(self.profile)
        .bind(id)
        .bind(minimum)
        .execute(&mut **tx)
        .await
        .map_err(internal("delay Prusa poll"))?;
        Ok(())
    }
}

impl Batch {
    pub fn keys(&self) -> Vec<Key> {
        self.0.iter().map(|b| b.key.clone()).collect()
    }

    /// A current listing can reveal a remap or local match. Removal and
    /// recovery during a slow list must also stop the detail request.
    pub async fn eligible(
        &self,
        account: &Accounts<'_>,
        action: Action,
        (key, hardware): DetailTarget,
    ) -> Result<bool, Failure> {
        let Some(binding) = self.0.iter().find(|b| b.key == key) else {
            return Ok(false);
        };
        binding
            .eligible(account.pool, account.profile, action, hardware)
            .await
            .map_err(|_api_error| Failure::Unavailable)
    }
}

impl Binding {
    async fn eligible<'a>(
        &self,
        db: impl sqlx::Executor<'a, Database = Postgres>,
        profile: Uuid,
        action: Action,
        hardware: Option<[u8; 32]>,
    ) -> ApiResult<bool> {
        // The view checks health using the saved digest. An unverified
        // binding needs one verified detail to establish its first match;
        // do not suppress that evidence based on listing data alone.
        sqlx::query_scalar(
            "select exists (
                 select 1 from prusa_poll_due p
                 where profile_id = $1 and account_id = $2 and verified_revision = $3 and id = $4
                   and provider_id = $5 and organization_id = $6
                   and (hardware is null or $7::bytea is null or hardware = $7)
             )",
        )
        .bind(profile)
        .bind(action.id)
        .bind(action.revision)
        .bind(self.id)
        .bind(&self.key.id)
        .bind(self.key.organization_id.as_deref().unwrap_or_default())
        .bind(hardware.as_ref().map(|h| h.as_slice()))
        .fetch_one(db)
        .await
        .map_err(internal("recheck due Prusa binding"))
    }
}

impl Change<'_> {
    pub async fn poll(&mut self, batch: Batch, page: &PrinterPage) -> ApiResult<()> {
        let action = Action {
            id: self.account,
            revision: self.revision,
        };
        let mut failed = Vec::new();
        for binding in batch.0 {
            let Some(printer) = page.find(&binding.key).filter(|p| p.tested) else {
                failed.push(binding.id);
                continue;
            };
            if binding.hardware.is_some() && printer.hardware.is_none() {
                failed.push(binding.id);
                continue;
            }
            if !binding
                .eligible(&mut *self.tx, self.profile, action, printer.hardware)
                .await?
            {
                continue;
            }
            match self.refresh(binding.id, printer).await {
                Ok(()) => {}
                Err(ApiError::Conflict(_)) => failed.push(binding.id),
                Err(error) => return Err(error),
            }
        }
        sqlx::query(
            "update prusa_printers set poll_retry_at = now() + interval '5 minutes'
             where profile_id = $1 and account_id = $2 and verified_revision = $3
               and id = any($4) and id in (select id from prusa_poll_due)",
        )
        .bind(self.profile)
        .bind(self.account)
        .bind(self.revision)
        .bind(failed)
        .execute(&mut *self.tx)
        .await
        .map_err(internal("delay failed Prusa details"))?;
        sqlx::query(
            "update prusa_accounts set poll_retry_at = null, poll_failures = 0
             where profile_id = $1 and id = $2",
        )
        .bind(self.profile)
        .bind(self.account)
        .execute(&mut *self.tx)
        .await
        .map_err(internal("reset Prusa poll backoff"))?;
        Ok(())
    }
}
