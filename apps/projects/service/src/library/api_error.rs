use std::fmt::Display;

use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};

#[derive(Debug, PartialEq)]
pub(super) struct ApiError(pub(super) StatusCode, pub(super) &'static str);

impl ApiError {
    pub(super) fn not_found() -> Self {
        Self(StatusCode::NOT_FOUND, "Project or revision not found.")
    }

    pub(super) fn invalid(message: &'static str) -> Self {
        Self(StatusCode::UNPROCESSABLE_ENTITY, message)
    }

    pub(super) fn size_limit() -> Self {
        Self(
            StatusCode::PAYLOAD_TOO_LARGE,
            "The selection exceeds a processing limit. Check the file count and import details.",
        )
    }

    pub(super) fn storage(operation: &'static str) -> Self {
        tracing::warn!(operation, "Projects storage unavailable");
        STORAGE_UNAVAILABLE
    }

    pub(super) fn local(operation: &'static str) -> Self {
        tracing::warn!(operation, "Projects temporary file unavailable");
        PROCESSING_UNAVAILABLE
    }

    pub(super) fn internal(operation: &'static str) -> Self {
        tracing::error!(operation, "Projects Library failed");
        REQUEST_FAILED
    }

    // The `_cause` forms give the same answers and keep the cause in the log.
    pub(super) fn storage_cause<E: Display>(operation: &'static str) -> impl FnOnce(E) -> Self {
        move |cause| {
            tracing::warn!(operation, %cause, "Projects storage unavailable");
            STORAGE_UNAVAILABLE
        }
    }

    pub(super) fn local_cause<E: Display>(operation: &'static str) -> impl FnOnce(E) -> Self {
        move |cause| {
            tracing::warn!(operation, %cause, "Projects temporary file unavailable");
            PROCESSING_UNAVAILABLE
        }
    }

    pub(super) fn internal_cause<E: Display>(operation: &'static str) -> impl FnOnce(E) -> Self {
        move |cause| {
            tracing::error!(operation, %cause, "Projects Library failed");
            REQUEST_FAILED
        }
    }
}

pub(super) const TRANSFERS_BUSY: ApiError = ApiError(
    StatusCode::SERVICE_UNAVAILABLE,
    "Project transfers are busy. Try again shortly.",
);
pub(super) const STORAGE_UNAVAILABLE: ApiError = ApiError(
    StatusCode::SERVICE_UNAVAILABLE,
    "Project storage is unavailable. Check the storage location and try again.",
);
pub(super) const PROCESSING_UNAVAILABLE: ApiError = ApiError(
    StatusCode::SERVICE_UNAVAILABLE,
    "Project file processing is unavailable. Check server temporary storage and try again.",
);
pub(super) const REQUEST_FAILED: ApiError = ApiError(
    StatusCode::INTERNAL_SERVER_ERROR,
    "Could not complete the Library request.",
);

impl From<sqlx::Error> for ApiError {
    fn from(error: sqlx::Error) -> Self {
        tracing::error!(code = ?error.as_database_error().and_then(|e| e.code()), "Projects Library database failed");
        REQUEST_FAILED
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        crate::json_error(self.0, self.1)
    }
}
