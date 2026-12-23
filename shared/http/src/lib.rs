//! How an API handler fails. A 500 is logged where it is created, so nothing fails silently.

use std::fmt::Display;

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::response::Response;

#[derive(Debug)]
pub enum ApiError {
    /// A status with no body, such as 400, 404, or a bare 409.
    Status(StatusCode),
    /// Clear private App content when external authorization itself was lost.
    Ingress(StatusCode),
    /// 422 with `{"error": reason}`: understood, but refused for a reason the screen can show.
    Refused(&'static str),
    /// A refusal with a stable code for the input the caller can correct.
    CodedRefusal {
        code: &'static str,
        reason: &'static str,
    },
    /// 409 with `{"error": reason}`: refused because of the current state.
    Conflict(&'static str),
    /// A conflict the client can recover from differently based on its code.
    CodedConflict {
        code: &'static str,
        reason: &'static str,
    },
    /// 503 with `{"error": reason}`: something this request depends on did not answer.
    Unavailable(&'static str),
    /// 502 with `{"code", "error"}`: a service this request reached failed, for a reason the
    /// screen can show.
    Upstream {
        code: &'static str,
        reason: &'static str,
    },
    /// 500. The cause was logged when this was created.
    Internal,
}

impl ApiError {
    pub fn internal(what: &str, error: impl Display) -> Self {
        tracing::error!(%error, "{what} failed");
        Self::Internal
    }
}

/// For `map_err`: logs `what` failed and turns the error into a 500.
pub fn internal<E: Display>(what: &'static str) -> impl FnOnce(E) -> ApiError {
    move |error| ApiError::internal(what, error)
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let reason = |status: StatusCode, reason: &str| {
            (status, Json(serde_json::json!({ "error": reason }))).into_response()
        };
        match self {
            Self::Status(status) => status.into_response(),
            Self::Ingress(status) => (status, [("x-filament-access", "denied")]).into_response(),
            Self::Refused(why) => reason(StatusCode::UNPROCESSABLE_ENTITY, why),
            Self::CodedRefusal { code, reason } => (
                StatusCode::UNPROCESSABLE_ENTITY,
                Json(serde_json::json!({ "code": code, "error": reason })),
            )
                .into_response(),
            Self::Conflict(why) => reason(StatusCode::CONFLICT, why),
            Self::CodedConflict { code, reason } => (
                StatusCode::CONFLICT,
                Json(serde_json::json!({ "code": code, "error": reason })),
            )
                .into_response(),
            Self::Unavailable(why) => reason(StatusCode::SERVICE_UNAVAILABLE, why),
            Self::Upstream { code, reason } => (
                StatusCode::BAD_GATEWAY,
                Json(serde_json::json!({ "code": code, "error": reason })),
            )
                .into_response(),
            Self::Internal => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
        }
    }
}

/// For `map_err`: a body that is not the JSON a handler asked for is a 400. The rejection's text
/// can quote what was sent, so only the kind of refusal is logged.
pub fn unread_body(rejection: JsonRejection) -> ApiError {
    tracing::debug!(status = %rejection.status(), "a request body was not read");
    ApiError::Status(StatusCode::BAD_REQUEST)
}

pub type ApiResult<T = Response> = Result<T, ApiError>;
