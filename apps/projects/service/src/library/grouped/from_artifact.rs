//! Copy a private, staged toolpath only after reviewing a specific Library destination.
use axum::Json;
use axum::extract::{State, rejection::JsonRejection};
use axum::http::{HeaderMap, StatusCode};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::PgTransaction;
use uuid::Uuid;

use super::{
    ApiError, Lease, Library, Profile, Receipt, Reply, STORAGE_TIMEOUT, SavedEntry, StagedFile,
};
use super::{conflict, copy, intake, private_project, settings, store, working};
use crate::library::{artifacts::lifecycle, files, models, transfer};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Selection {
    import_id: Uuid,
    artifact_id: Uuid,
    project_id: Uuid,
    location_id: Uuid,
    location_revision: Uuid,
    generation: i64,
    model_id: Option<Uuid>,
}

impl Selection {
    async fn check(&self, tx: &mut PgTransaction<'_>, profile: Uuid) -> Result<(), ApiError> {
        let location = private_project(
            tx,
            profile,
            self.project_id,
            self.location_revision,
            self.generation,
        )
        .await?;
        if location != self.location_id {
            return Err(conflict());
        }
        if let Some(model) = self.model_id {
            models::require(tx, self.project_id, model).await?;
        }
        Ok(())
    }

    async fn source(
        &self,
        tx: &mut PgTransaction<'_>,
        profile: Uuid,
    ) -> Result<store::Revision, ApiError> {
        self.check(tx, profile).await?;
        let source = sqlx::query_as(
            "select location_id, original->>'file_name' as file_name, original, manifest, manifest_sha256
             from project_artifacts where profile_id=$1 and id=$2
               and location_id is not null",
        )
        .bind(profile)
        .bind(self.artifact_id)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or_else(ApiError::not_found)?;
        lifecycle::require_usable(tx, self.artifact_id).await?;
        Ok(source)
    }

    async fn lock_source(&self, tx: &mut PgTransaction<'_>, profile: Uuid) -> Result<(), ApiError> {
        // Retention can change while bytes are in flight; only fence it for
        // publication. An upload's original and manifest are immutable.
        sqlx::query(
            "select id from project_artifacts
             where id=$1 and profile_id=$2 and location_id is not null for share",
        )
        .bind(self.artifact_id)
        .bind(profile)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or_else(ApiError::not_found)?;
        lifecycle::require_usable(tx, self.artifact_id).await
    }

    async fn copy(
        &self,
        tx: &mut PgTransaction<'_>,
        state: &Library,
        profile: Uuid,
        lease: &Lease,
    ) -> Result<StagedFile, ApiError> {
        let source = transfer::within(
            STORAGE_TIMEOUT,
            "load artifact source",
            self.source(tx, profile),
        )
        .await?;
        let staged = copy::stage(tx, state, lease, source, self.location_id).await?;
        let backend = transfer::within(STORAGE_TIMEOUT, "recheck attachment destination", async {
            self.check(tx, profile).await?;
            settings::backend(tx, state, self.location_id).await
        })
        .await?;
        copy::store(tx, state, self.location_id, &staged, &backend, lease).await?;
        Ok(staged)
    }

    async fn publish(
        &self,
        tx: &mut PgTransaction<'_>,
        profile: Uuid,
        staged: &StagedFile,
        intent: &[u8],
    ) -> Result<Receipt, ApiError> {
        self.check(tx, profile).await?;
        let save = files::Save::artifact(
            self.project_id,
            profile,
            staged,
            self.model_id,
            self.artifact_id,
        );
        let saved = save.publish_upload(tx).await?;
        let receipt = Receipt {
            project_id: self.project_id,
            entries: sqlx::types::Json(vec![SavedEntry {
                id: self.import_id,
                file_id: saved.file_id,
                revision_id: saved.revision_id,
                model_id: self.model_id,
                member: None,
                bundle_sha256: None,
            }]),
        };
        receipt.record(tx, profile, self.import_id, intent).await?;
        Ok(receipt)
    }
}

pub(super) async fn attach(
    State(state): State<Library>,
    profile: Profile,
    headers: HeaderMap,
    body: Result<Json<Selection>, JsonRejection>,
) -> Reply {
    intake::require_local(&headers, profile)?;
    let Json(plan) =
        body.map_err(|_rejection| ApiError::invalid("Check the artifact and destination."))?;
    let bytes = serde_json::to_vec(&("from-artifact:v1", &plan))
        .map_err(ApiError::internal_cause("encode artifact attachment"))?;
    let intent = Sha256::digest(bytes);
    let mut tx = state.pool.begin().await?;
    store::writer_location(&mut *tx, profile.0, plan.project_id, false).await?;
    if let Some(saved) = Receipt::replay(&mut tx, profile.0, plan.import_id, &intent).await? {
        return Ok((StatusCode::OK, Json(saved)));
    }
    let lease = state.begin_transfer()?;
    let result = copy::run(
        state.managed_storage.is_some(),
        "time out copying artifact",
        plan.copy(&mut tx, &state, profile.0, &lease),
    )
    .await?;
    if result.is_ok() {
        plan.lock_source(&mut tx, profile.0).await?;
    }
    // A concurrent commit may have changed the generation. Check the receipt
    // again under the same locks as a grouped import, after all storage I/O.
    store::writer_location(&mut *tx, profile.0, plan.project_id, true).await?;
    settings::lock(&mut tx).await?;
    if let Some(saved) = Receipt::replay(&mut tx, profile.0, plan.import_id, &intent).await? {
        return Ok((StatusCode::OK, Json(saved)));
    }
    let staged = result?;
    let receipt = plan.publish(&mut tx, profile.0, &staged, &intent).await?;
    settings::confirm_managed(&state, plan.location_id).await?;
    let incoming = (receipt.entries[0].revision_id, staged.content);
    working::commit(&state, tx, plan.project_id, Some(lease), Some(incoming)).await?;
    Ok((StatusCode::CREATED, Json(receipt)))
}
