//! When a private upload stops being usable. Its bytes go later, in `cleanup`.
//! The fixed periods and every protection live in `project_artifact_retention`.
use axum::Json;
use axum::extract::Path;
use axum::extract::State as Shared;
use axum::extract::rejection::JsonRejection;
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use sqlx::PgTransaction;
use uuid::Uuid;

use super::{ApiError, ArtifactPath, Library, Profile, intake, records, records::Artifact};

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

/// Call after locking the artifact. The lock's own statement may still see
/// the protections from before it waited; this later one cannot.
async fn load(tx: &mut PgTransaction<'_>, id: Uuid) -> Result<Retention, ApiError> {
    let retention: Retention = sqlx::query_as(
        "select state, reasons,
            to_char(removes_at at time zone 'UTC','YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') as removes_at
         from project_artifact_retention where artifact_id=$1",
    )
    .bind(id)
    .fetch_one(&mut **tx)
    .await?;
    if retention.state == State::Removed {
        return Err(not_found());
    }
    Ok(retention)
}

/// Serialize with new holds and attachments, which share-lock the same row.
async fn lock(tx: &mut PgTransaction<'_>, profile: Uuid, id: Uuid) -> Result<Retention, ApiError> {
    sqlx::query("select id from project_artifacts where id=$1 and profile_id=$2 for update")
        .bind(id)
        .bind(profile)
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
    sqlx::query(
        "update project_artifacts set pinned=$2,
            unused_since=case when pinned and not $2 then now() else unused_since end
         where id=$1",
    )
    .bind(id)
    .bind(pinned)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

pub(in crate::library) async fn list(
    Shared(state): Shared<Library>,
    profile: Profile,
) -> Result<([(&'static str, String); 1], Json<Listing>), ApiError> {
    let artifacts = sqlx::query_as(
        "select a.id, a.profile_id, a.location_id, a.origin, a.scope, a.kind, a.original,
            a.plates, r.state, r.reasons,
            to_char(a.created_at at time zone 'UTC','YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') as uploaded_at,
            to_char(r.removes_at at time zone 'UTC','YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') as removes_at
         from project_artifacts a join project_artifact_retention r on r.artifact_id=a.id
         where a.profile_id=$1 and r.state<>'removed' order by a.created_at desc, a.id",
    )
    .bind(profile.0)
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
    let change = match (decision.discarded, current.state) {
        (true, State::Kept) => {
            return Err(ApiError(
                StatusCode::CONFLICT,
                "This upload is pinned, saved in Library or needed for a print.",
            ));
        }
        (true, State::Unused) => "update project_artifacts set discarded_at=now() where id=$1",
        (false, State::Discarded) => {
            "update project_artifacts set discarded_at=null, unused_since=now() where id=$1"
        }
        // A repeated choice keeps its original deadline.
        _ => return Ok(Json(current)),
    };
    sqlx::query(change).bind(id).execute(&mut *tx).await?;
    let retention = load(&mut tx, id).await?;
    tx.commit().await?;
    Ok(Json(retention))
}

fn not_found() -> ApiError {
    ApiError(StatusCode::NOT_FOUND, "Artifact not found.")
}
