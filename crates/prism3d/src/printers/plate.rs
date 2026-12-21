//! Plate cleared: a person says the plate is clear after a job ended, so the card can return to
//! Idle. Prism3D keeps this itself; the printer is not told.

use axum::Json;
use axum::extract::Path;
use axum::extract::State;
use axum::http::StatusCode;
use serde::Deserialize;
use uuid::Uuid;

use super::store;
use crate::app::AppState;
use crate::error::ApiError;
use crate::error::ApiResult;
use crate::error::internal;

/// The ended job the person saw, by when Prism3D saw it end; null when it had already ended.
///
/// JSON only, as for every write: a cross-site form cannot send it without asking first.
#[derive(Deserialize)]
pub(super) struct Cleared {
    /// Required, though it may be null: a body without it is refused rather than read as an end
    /// Prism3D did not see, which would clear such a plate by mistake.
    #[serde(deserialize_with = "Option::deserialize")]
    ended_at: Option<f64>,
}

/// 204 once cleared. 409 while no ended job is on the plate, or when the job that ended is no
/// longer the one the person saw, so a late request cannot clear a later job's plate.
pub(super) async fn cleared(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    headers: axum::http::HeaderMap,
    Json(body): Json<Cleared>,
) -> ApiResult<StatusCode> {
    let caller = crate::sign_in::current_session(&state, &headers)
        .await
        .ok_or(ApiError::Status(StatusCode::UNAUTHORIZED))?;
    let mut tx = state
        .pool
        .begin()
        .await
        .map_err(internal("begin plate clearance"))?;
    if super::access::hold_operation(&caller, id, &mut tx)
        .await
        .map_err(internal("verify printer access"))?
        .is_none()
    {
        return Err(ApiError::Status(StatusCode::FORBIDDEN));
    }
    if store::clear_plate(&mut tx, id, body.ended_at)
        .await
        .map_err(internal("plate cleared"))?
    {
        tx.commit()
            .await
            .map_err(internal("commit plate clearance"))?;
        return Ok(StatusCode::NO_CONTENT);
    }
    drop(tx);
    let saved = store::printer(&state.pool, id)
        .await
        .map_err(internal("printer lookup"))?;
    Err(match saved {
        Some(_) => ApiError::Conflict("plate"),
        None => ApiError::Status(StatusCode::NOT_FOUND),
    })
}
