//! Personal label and camera edits share a single authorization and write.

use std::net::Ipv4Addr;

use serde::Deserialize;
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use super::{Accounts, STALE, Saved, camera, current};
use crate::error::{ApiResult, internal};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::prusa) struct Edit {
    id: Uuid,
    account_id: Uuid,
    revision: Uuid,
    pub name: String,
    #[serde(deserialize_with = "Option::deserialize")]
    pub location: Option<String>,
    #[serde(default, deserialize_with = "camera::sent")]
    pub buddy_camera: Option<Option<Ipv4Addr>>,
    pub cloud_snapshots: Option<bool>,
}

impl Accounts<'_> {
    pub async fn edit_printer(
        &self,
        mut tx: Transaction<'_, Postgres>,
        edit: Edit,
    ) -> ApiResult<()> {
        // Keep the locally checked grant current through the edit, even
        // if another request is replacing or revoking it.
        sqlx::query_as::<_, Saved>(
            "select id, name, revision, subject_hash, sealed_grant, checked_at
             from prusa_accounts where profile_id = $1 and id = $2 and revision = $3 for update",
        )
        .bind(self.profile)
        .bind(edit.account_id)
        .bind(edit.revision)
        .fetch_optional(&mut *tx)
        .await
        .map_err(internal("lock personal Prusa connection"))?
        .filter(|account| self.connected(account))
        .ok_or(STALE)?;

        let updated = sqlx::query(
            "update prusa_printers set name = $5, location = $6,
                 buddy_camera_ip = case when $7 then $8 else buddy_camera_ip end,
                 buddy_camera_id = case when $7 then $9 else buddy_camera_id end,
                 cloud_snapshots = coalesce($10, cloud_snapshots)
             where profile_id = $1 and account_id = $2 and verified_revision = $3 and id = $4",
        )
        .bind(self.profile)
        .bind(edit.account_id)
        .bind(edit.revision)
        .bind(edit.id)
        .bind(edit.name)
        .bind(edit.location)
        .bind(edit.buddy_camera.is_some())
        .bind(edit.buddy_camera.flatten().map(|ip| ip.to_string()))
        .bind(edit.buddy_camera.flatten().map(|_| Uuid::new_v4()))
        .bind(edit.cloud_snapshots)
        .execute(&mut *tx)
        .await
        .map_err(internal("edit personal Prusa printer"))?;
        current(updated.rows_affected())?;
        tx.commit()
            .await
            .map_err(internal("commit Prusa printer edit"))
    }
}
