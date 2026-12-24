//! Copy a private, staged toolpath only after reviewing a specific Library destination.
use axum::Json;
use axum::extract::{State, rejection::JsonRejection};
use axum::http::{HeaderMap, StatusCode};
use sea_query::extension::postgres::PgExpr;
use sea_query::{Expr, ExprTrait, LockType, PostgresQueryBuilder, Query, SelectStatement};
use sea_query_sqlx::SqlxBinder;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::{AssertSqlSafe, PgTransaction};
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
    fn owned_source(&self, profile: Uuid) -> SelectStatement {
        Query::select()
            .from("project_artifacts")
            .and_where(Expr::col("profile_id").eq(profile))
            .and_where(Expr::col("id").eq(self.artifact_id))
            .and_where(Expr::col("location_id").is_not_null())
            .take()
    }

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
        let (sql, args) = self
            .owned_source(profile)
            .columns(["location_id", "original", "manifest", "manifest_sha256"])
            .expr_as(
                Expr::col("original").cast_json_field("file_name"),
                "file_name",
            )
            .build_sqlx(PostgresQueryBuilder);
        let source = sqlx::query_as_with(AssertSqlSafe(sql), args)
            .fetch_optional(&mut **tx)
            .await?
            .ok_or_else(ApiError::not_found)?;
        lifecycle::require_usable(tx, self.artifact_id).await?;
        Ok(source)
    }

    async fn lock_source(&self, tx: &mut PgTransaction<'_>, profile: Uuid) -> Result<(), ApiError> {
        // Retention can change while bytes are in flight; only fence it for
        // publication. An upload's original and manifest are immutable.
        let (sql, args) = self
            .owned_source(profile)
            .column("id")
            .lock(LockType::Share)
            .build_sqlx(PostgresQueryBuilder);
        sqlx::query_with(AssertSqlSafe(sql), args)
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
