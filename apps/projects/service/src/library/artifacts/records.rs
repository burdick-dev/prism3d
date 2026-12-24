use std::num::NonZeroU64;

use axum::http::StatusCode;
use sea_query::{
    Expr, ExprTrait, Func, JoinType, LockType, OnConflict, PostgresQueryBuilder, Query, Returning,
};
use sea_query_sqlx::SqlxBinder;
use serde::Serialize;
use sqlx::types::Json;
use sqlx::{AssertSqlSafe, PgExecutor, PgTransaction};
use uuid::Uuid;

use super::inspect::Plate;
use super::lifecycle::State;
use crate::library::original::{Original, StagedFile};
use crate::library::{ApiError, store};

pub(super) const ARTIFACTS: &str = "project_artifacts";
pub(super) const RETENTION: &str = "project_artifact_retention";
pub(super) const ARTIFACT_COLUMNS: [&str; 8] = [
    "id",
    "profile_id",
    "location_id",
    "origin",
    "scope",
    "kind",
    "original",
    "plates",
];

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
    let visible = Query::select()
        .expr(Expr::val(1_i32))
        .from(RETENTION)
        .and_where(Expr::col("artifact_id").eq(id))
        .and_where(Expr::col("state").ne("removed"))
        .take();
    let (sql, args) = Query::select()
        .columns(ARTIFACT_COLUMNS)
        .from(ARTIFACTS)
        .and_where(Expr::col("profile_id").eq(profile))
        .and_where(Expr::col("id").eq(id))
        .and_where(Expr::exists(visible))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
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
    let (sql, args) = Query::select()
        .column("id")
        .from(ARTIFACTS)
        .and_where(Expr::col("profile_id").eq(profile))
        .and_where(Expr::col("id").eq(id))
        .lock(LockType::NoKeyUpdate)
        .build_sqlx(PostgresQueryBuilder);
    Ok(sqlx::query_with(AssertSqlSafe(sql), args)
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
        let (sql, args) = Query::select()
            .columns(
                ARTIFACT_COLUMNS
                    .into_iter()
                    .filter(|column| *column != "location_id")
                    .map(|column| ("a", column)),
            )
            .expr_as(
                Func::coalesce([Expr::col(("a", "location_id")), Expr::val(self.location_id)]),
                "location_id",
            )
            .column(("r", "state"))
            .from_as(ARTIFACTS, "a")
            .join_as(
                JoinType::InnerJoin,
                RETENTION,
                "r",
                Expr::col(("r", "artifact_id")).equals(("a", "id")),
            )
            .and_where(Expr::col(("a", "profile_id")).eq(self.profile_id))
            .and_where(Expr::col(("a", "upload_id")).eq(self.upload_id))
            .build_sqlx(PostgresQueryBuilder);
        let saved: Option<Saved> = sqlx::query_as_with(AssertSqlSafe(sql), args)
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
        let original = serde_json::to_value(&file.original)
            .map_err(ApiError::internal_cause("encode artifact original"))?;
        let plates = serde_json::to_value(plates)
            .map_err(ApiError::internal_cause("encode artifact plates"))?;
        let manifest = manifest
            .map(serde_json::to_value)
            .transpose()
            .map_err(ApiError::internal_cause("encode artifact manifest"))?;
        let (sql, args) = Query::insert()
            .into_table(ARTIFACTS)
            .columns([
                "profile_id",
                "upload_id",
                "location_id",
                "kind",
                "original",
                "plates",
                "manifest",
                "manifest_sha256",
            ])
            .values_panic([
                Expr::val(self.profile_id),
                Expr::val(self.upload_id),
                Expr::val(self.location_id),
                Expr::val(kind),
                Expr::val(original),
                Expr::val(plates),
                Expr::val(manifest),
                Expr::val(digest.map(|hash| hash.to_vec())),
            ])
            .on_conflict(
                OnConflict::columns(["profile_id", "upload_id"])
                    .do_nothing()
                    .to_owned(),
            )
            .returning(Returning::new().columns(ARTIFACT_COLUMNS))
            .build_sqlx(PostgresQueryBuilder);
        Ok(sqlx::query_as_with(AssertSqlSafe(sql), args)
            .fetch_optional(&mut **tx)
            .await?)
    }
}
