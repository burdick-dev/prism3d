//! The fleet's default view is saved per profile, even in an open workshop.

mod store;

use axum::Json;
use axum::Router;
use axum::extract::FromRequestParts;
use axum::extract::State;
use axum::http::StatusCode;
use axum::http::header;
use axum::http::request::Parts;
use axum::response::IntoResponse;
use axum::routing::get;
use serde::Deserialize;
use serde::Serialize;
use uuid::Uuid;

use crate::app::AppState;
use crate::error;
use crate::error::ApiError;
use crate::error::ApiResult;
use crate::sign_in::current_profile;

const UNAUTHORIZED: ApiError = ApiError::Status(StatusCode::UNAUTHORIZED);

pub(crate) fn routes() -> Router<AppState> {
    Router::new().route("/api/printers/display-preference", get(read).put(save))
}

/// Check the session before either handler runs (and before reading a PUT's body).
struct SignedInProfile(Uuid);

impl FromRequestParts<AppState> for SignedInProfile {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> ApiResult<Self> {
        current_profile(state, &parts.headers)
            .await
            .map(Self)
            .ok_or(UNAUTHORIZED)
    }
}

#[derive(Deserialize, Serialize, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[sqlx(type_name = "text", rename_all = "lowercase", no_pg_array)]
enum FleetView {
    Cards,
    Compact,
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
    Ok((
        [(header::CACHE_CONTROL, "no-store")],
        Json(Preference {
            default_view,
            profile_scope: profile,
        }),
    )
        .into_response())
}

async fn save(
    State(state): State<AppState>,
    SignedInProfile(profile): SignedInProfile,
    Json(preference): Json<Preference>,
) -> ApiResult<StatusCode> {
    // A request prepared before the browser switched profiles must not change either profile.
    if preference.profile_scope != profile {
        return Err(ApiError::Status(StatusCode::PRECONDITION_FAILED));
    }
    let saved = store::save(&state.pool, profile, preference.default_view)
        .await
        .map_err(error::internal("save fleet display preference"))?;
    if !saved {
        return Err(UNAUTHORIZED);
    }
    Ok(StatusCode::NO_CONTENT)
}
