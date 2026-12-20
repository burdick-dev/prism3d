use axum::http::StatusCode;
use serde::Serialize;
use sqlx::types::Json;
use sqlx::{PgExecutor, PgPool, PgTransaction};
use uuid::Uuid;

use super::inspect::Plate;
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
    plates: Json<Vec<Plate>>,
}

pub(super) async fn get(pool: &PgPool, profile: Uuid, id: Uuid) -> Result<Artifact, ApiError> {
    sqlx::query_as(
        "select id, profile_id, location_id, origin, scope, kind, original, plates
         from project_artifacts where profile_id=$1 and id=$2",
    )
    .bind(profile)
    .bind(id)
    .fetch_optional(pool)
    .await?
    .ok_or(ApiError(StatusCode::NOT_FOUND, "Artifact not found."))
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
        let saved: Option<Artifact> = sqlx::query_as(
            "select id, profile_id, location_id, origin, scope, kind, original, plates
             from project_artifacts where profile_id=$1 and upload_id=$2",
        )
        .bind(self.profile_id)
        .bind(self.upload_id)
        .fetch_optional(db)
        .await?;
        if let Some(artifact) = &saved
            && (artifact.location_id != self.location_id || artifact.original.0 != *original)
        {
            return Err(ApiError(
                StatusCode::CONFLICT,
                "This upload ID was used for another file or location.",
            ));
        }
        Ok(saved)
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
            .map_err(|_| ApiError::internal("hash artifact manifest"))?;
        let kind = if manifest.is_some() {
            "sliced_3mf"
        } else {
            "gcode"
        };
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
