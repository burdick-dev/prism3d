//! The fleet's default view is saved per profile, even in an open workshop.

mod store;

use axum::Json;
use axum::Router;
use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::get;
use serde::Deserialize;
use serde::Serialize;
use uuid::Uuid;

use super::profile_preferences::SignedInProfile;
use super::profile_preferences::UNAUTHORIZED;
use super::profile_preferences::no_store_json;
use crate::app::AppState;
use crate::error;
use crate::error::ApiResult;

pub(super) fn routes() -> Router<AppState> {
    Router::new().route("/api/printers/display-preference", get(read).put(save))
}

#[derive(Deserialize, Serialize, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[sqlx(type_name = "text", rename_all = "lowercase", no_pg_array)]
enum FleetView {
    Cards,
    Compact,
    Cameras,
}

#[derive(Deserialize, Serialize)]
struct Preference {
    default_view: FleetView,
    profile_scope: Uuid,
}

async fn read(
    State(state): State<AppState>,
    SignedInProfile(profile): SignedInProfile,
) -> ApiResult {
    let default_view = store::read(&state.pool, profile)
        .await
        .map_err(error::internal("read fleet display preference"))?
        .ok_or(UNAUTHORIZED)?;
    Ok(no_store_json(Preference {
        default_view,
        profile_scope: profile,
    }))
}

async fn save(
    State(state): State<AppState>,
    profile: SignedInProfile,
    Json(preference): Json<Preference>,
) -> ApiResult<StatusCode> {
    profile.require_scope(preference.profile_scope)?;
    let saved = store::save(&state.pool, profile.0, preference.default_view)
        .await
        .map_err(error::internal("save fleet display preference"))?;
    if !saved {
        return Err(UNAUTHORIZED);
    }
    Ok(StatusCode::NO_CONTENT)
}
