//! The fleet's default view is saved per profile, even in an open workshop.

mod store;

use axum::Json;
use axum::Router;
use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::get;
use serde::Deserialize;
use serde::Serialize;

use super::profile_preferences::ScopedPreference;
use super::profile_preferences::SignedInProfile;
use super::profile_preferences::save_response;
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
}

async fn read(State(state): State<AppState>, profile: SignedInProfile) -> ApiResult {
    let view = store::read(&state.pool, profile.0)
        .await
        .map_err(error::internal("read fleet display preference"))?;
    profile.read_response(view.map(|default_view| Preference { default_view }))
}

async fn save(
    State(state): State<AppState>,
    profile: SignedInProfile,
    Json(input): Json<ScopedPreference<Preference>>,
) -> ApiResult<StatusCode> {
    let preference = profile.require_scope(input)?;
    let saved = store::save(&state.pool, profile.0, preference.default_view)
        .await
        .map_err(error::internal("save fleet display preference"))?;
    save_response(saved)
}
