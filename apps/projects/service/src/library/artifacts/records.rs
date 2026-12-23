use std::num::NonZeroU64;

use axum::http::StatusCode;
use serde::Serialize;
use sqlx::types::Json;
use sqlx::{PgExecutor, PgTransaction};
use uuid::Uuid;

use super::inspect::Plate;
use super::lifecycle::State;
use crate::library::original::{Original, StagedFile};
use crate::library::{ApiError, store};

#[derive(Serialize, sqlx::FromRow)]
pub(in crate::library) struct Artifact {
    id: Uuid,
    profile_id: Uuid,
    pub(super) location_id: Uuid,
    origin: String,
    scope: String,
    pub(super) kind: String,
    pub(super) original: Json<Original>,
    pub(super) plates: Json<Vec<Plate>>,
}

impl Artifact {
    pub(super) fn loose_gcode_size(&self) -> Option<NonZeroU64> {
        let [plate] = self.plates.as_slice() else {
            return None;
        };
        if self.kind == "gcode" && plate.number.is_none() && self.original.size <= 64 * 1024 * 1024
        {
            NonZeroU64::new(self.original.size)
        } else {
            None
        }
    }
}

pub(super) async fn get(
    db: impl PgExecutor<'_>,
    profile: Uuid,
    id: Uuid,
) -> Result<Artifact, ApiError> {
    sqlx::query_as(
        "select id, profile_id, location_id, origin, scope, kind, original, plates
         from project_artifacts where profile_id=$1 and id=$2 and exists (
             select from project_artifact_retention where artifact_id=$2 and state<>'removed')",
    )
    .bind(profile)
    .bind(id)
    .fetch_optional(db)
    .await?
    .ok_or(ApiError(StatusCode::NOT_FOUND, "Artifact not found."))
}

pub(super) async fn lock_owned(
    tx: &mut PgTransaction<'_>,
    profile: Uuid,
    id: Uuid,
) -> Result<bool, sqlx::Error> {
    // Serialize v1 acquisitions with each other and with discard/reclamation.
    // Leave the tombstone visible to its owner for an exact hold retry.
    Ok(sqlx::query(
        "select id from project_artifacts where profile_id=$1 and id=$2 for no key update",
    )
    .bind(profile)
    .bind(id)
    .fetch_optional(&mut **tx)
    .await?
    .is_some())
}

#[derive(sqlx::FromRow)]
struct Saved {
    #[sqlx(flatten)]
    artifact: Artifact,
    state: State,
}

pub(super) struct Receipt {
    pub profile_id: Uuid,
    pub upload_id: Uuid,
    pub location_id: Uuid,
}

impl Receipt {
    pub async fn replay<'a>(
        &self,
        db: impl PgExecutor<'a>,
        original: &Original,
    ) -> Result<Option<Artifact>, ApiError> {
        let saved: Option<Saved> = sqlx::query_as(
            "select id, profile_id, coalesce(location_id,$3) as location_id, origin, scope,
                    kind, original, plates, state
             from project_artifacts join project_artifact_retention on artifact_id=id
             where profile_id=$1 and upload_id=$2",
        )
        .bind(self.profile_id)
        .bind(self.upload_id)
        .bind(self.location_id)
        .fetch_optional(db)
        .await?;
        let Some(Saved { artifact, state }) = saved else {
            return Ok(None);
        };
        if artifact.location_id != self.location_id || artifact.original.0 != *original {
            return Err(ApiError(
                StatusCode::CONFLICT,
                "This upload ID was used for another file or location.",
            ));
        }
        // A delayed retry must not bring back a file its owner discarded.
        if matches!(state, State::Discarded | State::Removed) {
            return Err(ApiError(
                StatusCode::GONE,
                "This upload was discarded or expired. Choose the file again to start a new one.",
            ));
        }
        Ok(Some(artifact))
    }

    pub async fn claim(
        &self,
        tx: &mut PgTransaction<'_>,
        file: &StagedFile,
        plates: &[Plate],
    ) -> Result<Option<Artifact>, ApiError> {
        let manifest = file.parts.as_ref().map(|parts| parts.manifest());
        let digest = manifest
            .map(store::manifest_digest)
            .transpose()
            .map_err(ApiError::internal_cause("hash artifact manifest"))?;
        let kind = super::inspect::kind(file);
        Ok(sqlx::query_as(
            "insert into project_artifacts
             (profile_id,upload_id,location_id,kind,original,plates,manifest,manifest_sha256)
             values ($1,$2,$3,$4,$5,$6,$7,$8)
             on conflict (profile_id,upload_id) do nothing
             returning id, profile_id, location_id, origin, scope, kind, original, plates",
        )
        .bind(self.profile_id)
        .bind(self.upload_id)
        .bind(self.location_id)
        .bind(kind)
        .bind(Json(&file.original))
        .bind(Json(plates))
        .bind(manifest.map(Json))
        .bind(digest.as_ref().map(|hash| hash.as_slice()))
        .fetch_optional(&mut **tx)
        .await?)
    }
}
