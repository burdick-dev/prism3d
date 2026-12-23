//! Shared HTTP rules for preferences belonging to a signed-in profile.

use axum::Json;
use axum::extract::FromRequestParts;
use axum::http::StatusCode;
use axum::http::header;
use axum::http::request::Parts;
use axum::response::IntoResponse;
use prism3d_contracts::host::identity_v1::{Admission, AdmissionTarget};
use serde::Deserialize;
use serde::Serialize;
use uuid::Uuid;

use crate::app::AppState;
use crate::error::{ApiError, ApiResult};

const UNAUTHORIZED: ApiError = ApiError::Status(StatusCode::UNAUTHORIZED);

#[derive(Deserialize, Serialize)]
pub(super) struct ScopedPreference<T> {
    #[serde(flatten)]
    preference: T,
    profile_scope: Uuid,
}

/// Check the session before a handler runs, including before reading a PUT's body.
pub(super) struct SignedInProfile(pub(super) Uuid);

impl FromRequestParts<AppState> for SignedInProfile {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> ApiResult<Self> {
        let (caller, _) = state
            .identity
            .session(&parts.headers)
            .await
            .ok()
            .flatten()
            .ok_or(UNAUTHORIZED)?;
        match state
            .identity
            .admit(&caller, AdmissionTarget::Profile)
            .await
        {
            Ok(Admission::Profile(profile)) => Ok(Self(profile.into())),
            _ => Err(UNAUTHORIZED),
        }
    }
}

impl SignedInProfile {
    /// A draft prepared under a different profile must not change either profile.
    pub(super) fn require_scope<T>(&self, input: ScopedPreference<T>) -> ApiResult<T> {
        if input.profile_scope != self.0 {
            return Err(ApiError::Status(StatusCode::PRECONDITION_FAILED));
        }
        Ok(input.preference)
    }

    pub(super) fn read_response(&self, preference: Option<impl Serialize>) -> ApiResult {
        let body = ScopedPreference {
            preference: preference.ok_or(UNAUTHORIZED)?,
            profile_scope: self.0,
        };
        Ok(([(header::CACHE_CONTROL, "no-store")], Json(body)).into_response())
    }
}

/// A profile removed after the session check cannot have its preferences saved.
pub(super) fn save_response(saved: bool) -> ApiResult<StatusCode> {
    saved.then_some(StatusCode::NO_CONTENT).ok_or(UNAUTHORIZED)
}
