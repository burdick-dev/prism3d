//! The fleet's default view is saved per profile, even in an open workshop.

mod store;

use axum::Json;
use axum::Router;
use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::get;
use prism3d_identity::Host;
use prism3d_identity::error::{ApiResult, internal};
use serde::Deserialize;
use serde::Serialize;

use super::profile_preferences::ScopedPreference;
use super::profile_preferences::SignedInProfile;
use super::profile_preferences::save_response;

pub(super) fn routes() -> Router<Host> {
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

async fn read(State(state): State<Host>, profile: SignedInProfile) -> ApiResult {
    let view = store::read(&state.pool, profile.0)
        .await
        .map_err(internal("read fleet display preference"))?;
    profile.read_response(view.map(|default_view| Preference { default_view }))
}

async fn save(
    State(state): State<Host>,
    profile: SignedInProfile,
    Json(input): Json<ScopedPreference<Preference>>,
) -> ApiResult<StatusCode> {
    let preference = profile.require_scope(input)?;
    let saved = store::save(&state.pool, profile.0, preference.default_view)
        .await
        .map_err(internal("save fleet display preference"))?;
    save_response(saved)
}
