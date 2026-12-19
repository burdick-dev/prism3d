//! Shared HTTP rules for preferences belonging to a signed-in profile.

use axum::Json;
use axum::Router;
use axum::extract::FromRequestParts;
use axum::http::StatusCode;
use axum::http::header;
use axum::http::request::Parts;
use axum::response::IntoResponse;
use axum::response::Response;
use serde::Serialize;
use uuid::Uuid;

use crate::app::AppState;
use crate::error::ApiError;
use crate::error::ApiResult;
use crate::sign_in::current_profile;

pub(super) const UNAUTHORIZED: ApiError = ApiError::Status(StatusCode::UNAUTHORIZED);

pub(crate) fn routes() -> Router<AppState> {
    super::display_preference::routes().merge(super::camera_preferences::routes())
}

/// Check the session before a handler runs, including before reading a PUT's body.
pub(super) struct SignedInProfile(pub(super) Uuid);

impl FromRequestParts<AppState> for SignedInProfile {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> ApiResult<Self> {
        current_profile(state, &parts.headers)
            .await
            .map(Self)
            .ok_or(UNAUTHORIZED)
    }
}

impl SignedInProfile {
    /// A draft prepared under a different profile must not change either profile.
    pub(super) fn require_scope(&self, scope: Uuid) -> ApiResult<()> {
        if scope != self.0 {
            return Err(ApiError::Status(StatusCode::PRECONDITION_FAILED));
        }
        Ok(())
    }
}

pub(super) fn no_store_json(value: impl Serialize) -> Response {
    ([(header::CACHE_CONTROL, "no-store")], Json(value)).into_response()
}
