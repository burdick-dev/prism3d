//! Shared HTTP rules for preferences belonging to a signed-in profile.

use axum::Json;
use axum::extract::FromRequestParts;
use axum::http::StatusCode;
use axum::http::header;
use axum::http::request::Parts;
use axum::response::IntoResponse;
use prism3d_contracts::host::identity_v1::{Action, Admission, AdmissionTarget, Caller, ProfileId};
use serde::Deserialize;
use serde::Serialize;
use uuid::Uuid;

use crate::app::AppState;
use crate::error::{ApiError, ApiResult, internal};
use crate::permissions::GrantHold;

const UNAUTHORIZED: ApiError = ApiError::Status(StatusCode::UNAUTHORIZED);

#[derive(Deserialize, Serialize)]
pub(super) struct ScopedPreference<T> {
    #[serde(flatten)]
    preference: T,
    profile_scope: Uuid,
}

/// Check the session before a handler runs, including before reading a PUT's body.
pub(super) struct SignedInProfile {
    pub(super) id: ProfileId,
    caller: Caller,
}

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
            Ok(Admission::Profile(id)) => Ok(Self { id, caller }),
            _ => Err(UNAUTHORIZED),
        }
    }
}

impl SignedInProfile {
    /// A draft prepared under a different profile must not change either profile.
    pub(super) fn require_scope<T>(&self, input: ScopedPreference<T>) -> ApiResult<T> {
        if input.profile_scope != Uuid::from(self.id) {
            return Err(ApiError::Status(StatusCode::PRECONDITION_FAILED));
        }
        Ok(input.preference)
    }

    /// Keep the matching profile and session current through local storage I/O.
    pub(super) async fn hold(&self, state: &AppState) -> ApiResult<GrantHold> {
        state
            .identity
            .hold(&self.caller, &[Action::Personal { owner: self.id }])
            .await
            .map_err(internal("authorize Machines preferences"))?
            .map(|(_, hold)| hold)
            .ok_or(UNAUTHORIZED)
    }

    pub(super) fn read_response(&self, preference: impl Serialize) -> ApiResult {
        let body = ScopedPreference {
            preference,
            profile_scope: self.id.into(),
        };
        Ok(([(header::CACHE_CONTROL, "no-store")], Json(body)).into_response())
    }
}

pub(super) fn save_response(saved: bool) -> ApiResult<StatusCode> {
    saved.then_some(StatusCode::NO_CONTENT).ok_or(UNAUTHORIZED)
}
