//! OBS sources have no session, fleet endpoint or printer commands. Every
//! read and media connection is authorized by a single read-only grant.

mod data;
mod tokens;

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, header};
use axum::routing::get;
use axum::{Json, Router};
use serde_json::{Value, json};

use super::{camera::overlay, store};
use crate::app::AppState;
use crate::error::{ApiError, ApiResult, internal};

use overlay::video_key;
pub(super) use tokens::routes as admin_routes;

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/overlay", get(read))
        .merge(overlay::routes())
}

pub(super) const DENIED: ApiError = ApiError::Status(StatusCode::UNAUTHORIZED);

pub(super) async fn video(state: &AppState, secret: &str) -> ApiResult<overlay::Video> {
    let grant = tokens::lookup(&state.pool, secret).await?;
    Ok(overlay::Video {
        printer: grant.printer_id,
        id: grant.id,
        key: grant.video_key.ok_or(DENIED)?,
        expires_at: grant.expires_at,
    })
}

async fn read(State(state): State<AppState>, headers: HeaderMap) -> ApiResult<Json<Value>> {
    let secret = headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .ok_or(DENIED)?;
    let grant = tokens::lookup(&state.pool, secret).await?;
    let printer = store::printer(&state.pool, grant.printer_id)
        .await
        .map_err(internal("overlay printer"))?
        .ok_or(DENIED)?;
    let mut result = json!({
        "data": data::shared(&printer, &grant.fields),
        "expires_at": grant.expires_at,
    });
    if let Some(key) = grant.video_key {
        // Discovery can disappear while Moonraker reconnects. An unchanged
        // grant may recover, but never share a different discovered camera.
        let current = video_key(&state, printer.id, grant.id).await?;
        if !current.is_some_and(|value| key == value) {
            return Err(ApiError::Unavailable("camera"));
        }
        result["camera"] = overlay::presentation(&printer).ok_or(DENIED)?;
    }
    // A connection edit or revocation can race a printer read.
    tokens::lookup(&state.pool, secret).await?;
    Ok(Json(result))
}
