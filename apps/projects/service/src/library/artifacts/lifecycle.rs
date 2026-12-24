//! When a private upload stops being usable. Its bytes go later, in `cleanup`.
//! The fixed periods and every protection live in `project_artifact_retention`.
use axum::Json;
use axum::extract::Path;
use axum::extract::State as Shared;
use axum::extract::rejection::JsonRejection;
use axum::http::StatusCode;
use sea_query::{Expr, ExprTrait, Func, JoinType, LockType, Order, PostgresQueryBuilder, Query};
use sea_query_sqlx::SqlxBinder;
use serde::{Deserialize, Serialize};
use sqlx::{AssertSqlSafe, PgTransaction};
use uuid::Uuid;

use super::{
    ApiError, ArtifactPath, Library, Profile, intake,
    records::{self, ARTIFACT_COLUMNS, ARTIFACTS, Artifact, RETENTION},
};

#[derive(Clone, Copy, PartialEq, Eq, Serialize, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "text", rename_all = "snake_case")]
pub(in crate::library) enum State {
    Kept,
    Unused,
    Discarded,
    Removed,
}

#[derive(Serialize, sqlx::FromRow)]
pub(in crate::library) struct Retention {
    state: State,
    reasons: Vec<String>,
    removes_at: Option<String>,
}

#[derive(Serialize, sqlx::FromRow)]
struct Entry {
    uploaded_at: String,
    #[serde(flatten)]
    #[sqlx(flatten)]
    artifact: Artifact,
    #[serde(flatten)]
    #[sqlx(flatten)]
    retention: Retention,
}

#[derive(Serialize)]
pub(in crate::library) struct Listing {
    artifacts: Vec<Entry>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::library) struct Decision {
    discarded: bool,
}

fn utc_timestamp(column: Expr) -> Expr {
    Func::cust("to_char")
        .arg(Func::cust("timezone").arg("UTC").arg(column))
        .arg("YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"")
        .into()
}

/// Call after locking the artifact. The lock's own statement may still see
/// the protections from before it waited; this later one cannot.
async fn load(tx: &mut PgTransaction<'_>, id: Uuid) -> Result<Retention, ApiError> {
    let (sql, args) = Query::select()
        .columns(["state", "reasons"])
        .expr_as(utc_timestamp(Expr::col("removes_at")), "removes_at")
        .from(RETENTION)
        .and_where(Expr::col("artifact_id").eq(id))
        .build_sqlx(PostgresQueryBuilder);
    let retention: Retention = sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_one(&mut **tx)
        .await?;
    if retention.state == State::Removed {
        return Err(not_found());
    }
    Ok(retention)
}

/// Serialize with new holds and attachments, which share-lock the same row.
async fn lock(tx: &mut PgTransaction<'_>, profile: Uuid, id: Uuid) -> Result<Retention, ApiError> {
    let (sql, args) = Query::select()
        .column("id")
        .from(ARTIFACTS)
        .and_where(Expr::col("id").eq(id))
        .and_where(Expr::col("profile_id").eq(profile))
        .lock(LockType::Update)
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or_else(not_found)?;
    load(tx, id).await
}

/// A locked upload that is neither discarded nor past its period.
pub(in crate::library) async fn require_usable(
    tx: &mut PgTransaction<'_>,
    id: Uuid,
) -> Result<(), ApiError> {
    if load(tx, id).await?.state == State::Discarded {
        return Err(ApiError(
            StatusCode::CONFLICT,
            "Recover this upload before using it.",
        ));
    }
    Ok(())
}

pub(in crate::library) async fn pin(
    tx: &mut PgTransaction<'_>,
    profile: Uuid,
    id: Uuid,
    pinned: bool,
) -> Result<(), ApiError> {
    lock(tx, profile, id).await?;
    require_usable(tx, id).await?;
    let unused_since = Expr::case(
        Expr::col("pinned").and(Expr::val(!pinned)),
        Func::cust("now"),
    )
    .finally(Expr::col("unused_since"));
    let (sql, args) = Query::update()
        .table(ARTIFACTS)
        .value("pinned", pinned)
        .value("unused_since", unused_since)
        .and_where(Expr::col("id").eq(id))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

pub(in crate::library) async fn list(
    Shared(state): Shared<Library>,
    profile: Profile,
) -> Result<([(&'static str, String); 1], Json<Listing>), ApiError> {
    let (sql, args) = Query::select()
        .columns(ARTIFACT_COLUMNS.map(|column| ("a", column)))
        .columns([("r", "state"), ("r", "reasons")])
        .expr_as(utc_timestamp(Expr::col(("a", "created_at"))), "uploaded_at")
        .expr_as(utc_timestamp(Expr::col(("r", "removes_at"))), "removes_at")
        .from_as(ARTIFACTS, "a")
        .join_as(
            JoinType::InnerJoin,
            RETENTION,
            "r",
            Expr::col(("r", "artifact_id")).equals(("a", "id")),
        )
        .and_where(Expr::col(("a", "profile_id")).eq(profile.0))
        .and_where(Expr::col(("r", "state")).ne("removed"))
        .order_by(("a", "created_at"), Order::Desc)
        .order_by(("a", "id"), Order::Asc)
        .build_sqlx(PostgresQueryBuilder);
    let artifacts = sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_all(&state.pool)
        .await?;
    // An upload from this page must still belong to the profile it was read for.
    let scope = [(intake::SCOPE, profile.0.to_string())];
    Ok((scope, Json(Listing { artifacts })))
}

pub(in crate::library) async fn show(
    Shared(state): Shared<Library>,
    profile: Profile,
    path: ArtifactPath,
) -> Result<Json<Retention>, ApiError> {
    let Path(id) = path.map_err(|_rejection| not_found())?;
    // Reading must not wait for a long copy that holds the row lock.
    records::get(&state.pool, profile.0, id).await?;
    let mut tx = state.pool.begin().await?;
    load(&mut tx, id).await.map(Json)
}

pub(in crate::library) async fn decide(
    Shared(state): Shared<Library>,
    profile: Profile,
    path: ArtifactPath,
    body: Result<Json<Decision>, JsonRejection>,
) -> Result<Json<Retention>, ApiError> {
    let Path(id) = path.map_err(|_rejection| not_found())?;
    let Json(decision) =
        body.map_err(|_rejection| ApiError::invalid("Choose whether to discard this upload."))?;
    let mut tx = state.pool.begin().await?;
    let current = lock(&mut tx, profile.0, id).await?;
    let mut change = Query::update();
    match (decision.discarded, current.state) {
        (true, State::Kept) => {
            return Err(ApiError(
                StatusCode::CONFLICT,
                "This upload is pinned, saved in Library or needed for a print.",
            ));
        }
        (true, State::Unused) => change.value("discarded_at", Func::cust("now")),
        (false, State::Discarded) => change
            .value("discarded_at", Expr::null())
            .value("unused_since", Func::cust("now")),
        // A repeated choice keeps its original deadline.
        _ => return Ok(Json(current)),
    };
    let (sql, args) = change
        .table(ARTIFACTS)
        .and_where(Expr::col("id").eq(id))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut *tx)
        .await?;
    let retention = load(&mut tx, id).await?;
    tx.commit().await?;
    Ok(Json(retention))
}

fn not_found() -> ApiError {
    ApiError(StatusCode::NOT_FOUND, "Artifact not found.")
}
