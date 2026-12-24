//! Passkeys and recovery codes belong to the person signing in, not the workshop.
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::routing::{patch, post};
use axum::{Json, Router};
use sea_query::{Expr, ExprTrait, LockType, PostgresQueryBuilder, Query};
use sea_query_sqlx::SqlxBinder;
use serde::Deserialize;
use sqlx::{AssertSqlSafe, PgTransaction};
use uuid::Uuid;

use super::device_codes::{self, Kind, Made};
use super::passkey_store;
use super::people::GONE;
use super::permissions::{self, Action};
use super::profiles::profile_name;
use super::session::current_session;
use crate::app::AppState;
use crate::error::{ApiError, ApiResult, internal};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/people/device-code", post(device_code))
        .route("/api/people/{id}/recovery-code", post(recovery_code))
        .route(
            "/api/people/passkeys/{id}",
            patch(rename_passkey).delete(remove_passkey),
        )
}

// Serialize code rotation and last-key checks with other credential and
// role changes. A valid profile works even when the workshop is open.
async fn owner(
    state: &AppState,
    headers: &HeaderMap,
    fresh: bool,
) -> ApiResult<(PgTransaction<'static>, Uuid)> {
    let caller = current_session(state, headers).await.ok_or(GONE)?;
    if fresh && !caller.recent() {
        return Err(GONE);
    }
    let mut tx = state
        .pool
        .begin()
        .await
        .map_err(internal("credential owner"))?;
    let (sql, args) = Query::select()
        .column("id")
        .from("profiles")
        .and_where(Expr::col("id").eq(caller.profile_id))
        .lock(LockType::Update)
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut *tx)
        .await
        .map_err(internal("credential owner"))?;
    if !permissions::hold(&mut tx, &caller, Action::Personal(caller.profile_id))
        .await
        .map_err(internal("credential owner"))?
    {
        return Err(GONE);
    }
    Ok((tx, caller.profile_id))
}

type Created = (
    StatusCode,
    [(header::HeaderName, &'static str); 1],
    Json<Made>,
);

async fn device_code(State(state): State<AppState>, headers: HeaderMap) -> ApiResult<Created> {
    let (tx, profile) = owner(&state, &headers, true).await?;
    issue(tx, profile, Kind::Device).await
}

async fn recovery_code(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> ApiResult<Created> {
    let (tx, profile) = owner(&state, &headers, true).await?;
    if id != profile {
        return Err(GONE);
    }
    issue(tx, profile, Kind::Recovery).await
}

async fn issue(mut tx: PgTransaction<'_>, profile: Uuid, kind: Kind) -> ApiResult<Created> {
    let made = device_codes::make(&mut tx, kind, profile)
        .await
        .map_err(internal("device code"))?;
    tx.commit().await.map_err(internal("device code"))?;
    Ok((
        StatusCode::CREATED,
        [(header::CACHE_CONTROL, "private, no-store")],
        Json(made),
    ))
}

#[derive(Deserialize)]
struct Rename {
    label: String,
}

async fn rename_passkey(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(body): Json<Rename>,
) -> ApiResult<StatusCode> {
    let (mut tx, profile) = owner(&state, &headers, false).await?;
    let label = profile_name(&body.label).ok_or(ApiError::Status(StatusCode::BAD_REQUEST))?;
    let renamed = passkey_store::rename(&mut tx, id, profile, &label)
        .await
        .map_err(internal("rename passkey"))?;
    tx.commit().await.map_err(internal("rename passkey"))?;
    if !renamed {
        return Err(ApiError::Status(StatusCode::NOT_FOUND));
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn remove_passkey(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    let (mut tx, profile) = owner(&state, &headers, true).await?;
    let (still_there, left) = passkey_store::removal_status(&mut tx, id, profile)
        .await
        .map_err(internal("remove passkey"))?;
    if !still_there {
        return Ok(StatusCode::NO_CONTENT);
    }
    if left <= 1 {
        return Err(ApiError::Conflict(
            "This is the last passkey on the profile. Remove the profile instead.",
        ));
    }
    passkey_store::remove(&mut tx, id, profile)
        .await
        .map_err(internal("remove passkey"))?;
    tx.commit().await.map_err(internal("remove passkey"))?;
    Ok(StatusCode::NO_CONTENT)
}
