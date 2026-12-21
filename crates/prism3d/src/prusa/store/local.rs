//! The only data needed from a personal binding to verify a local printer
//! is its hardware digest. Lock the grant before its dependent binding.

use sqlx::PgConnection;
use uuid::Uuid;

use super::{Accounts, Action, STALE, Saved};
use crate::error::{ApiError, ApiResult, internal};

impl Accounts<'_> {
    pub(in crate::prusa) async fn binding_hardware(
        &self,
        db: &mut PgConnection,
        account: Action,
        printer: Uuid,
    ) -> ApiResult<[u8; 32]> {
        sqlx::query_as::<_, Saved>(
            "select id, name, revision, subject_hash, sealed_grant, checked_at
             from prusa_accounts where profile_id = $1 and id = $2 and revision = $3 for share",
        )
        .bind(self.profile)
        .bind(account.id)
        .bind(account.revision)
        .fetch_optional(&mut *db)
        .await
        .map_err(internal("check personal Prusa connection"))?
        .filter(|saved| self.connected(saved))
        .ok_or(STALE)?;

        let hardware: Option<Vec<u8>> = sqlx::query_scalar(
            "select hardware from prusa_printers where profile_id = $1 and account_id = $2
             and verified_revision = $3 and id = $4 for share",
        )
        .bind(self.profile)
        .bind(account.id)
        .bind(account.revision)
        .bind(printer)
        .fetch_optional(db)
        .await
        .map_err(internal("check personal Prusa printer"))?
        .ok_or(STALE)?;
        hardware.and_then(|value| value.try_into().ok()).ok_or(ApiError::CodedConflict {
            code: "prusa_cloud_identity_missing",
            reason: "Prusa Connect has not verified a serial number for this printer. Refresh it and try again.",
        })
    }
}
