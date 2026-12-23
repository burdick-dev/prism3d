//! How a request that cannot be done is answered.

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::response::Response;
use prism3d_contracts::host::configuration_v1::SourceError;
use serde_json::json;

use crate::network::Overlap;
use crate::network::OverlapCode;
use crate::tailscale::api::ReadFailure;

#[derive(Debug)]
pub enum Failure {
    /// The caller no longer has permission to make this change.
    Forbidden,
    /// The App's external authorization changed or could not be verified.
    Ingress(StatusCode),
    /// The body could not be read as the form: not JSON (400), not sent as JSON (415), or a
    /// field of the wrong kind (422). Axum's status, in the same envelope as every other failure.
    Unreadable(StatusCode, String),
    /// The request breaks a rule. 422, with words the app can show.
    Refused(String),
    /// The request clashes with what is stored. 409, with words the app can show.
    Conflict(String),
    /// 409, identifying the settings list and, when still present, the entry that blocked a write.
    NetworkOverlap {
        code: OverlapCode,
        overlap: Option<Overlap>,
        message: String,
    },
    /// The tailnet could not be read with the proposed credential. 422, with a stable reason.
    TailscaleRead(ReadFailure),
    /// 409 with a code telling Settings to reload the Home Assistant picker.
    HomeAssistantSourceChanged,
    /// The Host could not prove which Home Assistant source currently applies.
    HomeAssistantSourceUnavailable,
    /// A conditional operation couldn't verify the registered Machines owner.
    MachinesUnavailable,
    /// Latest usage or the local restoration history could not be verified.
    InventoryHistoryUnavailable,
    StalePlacementReview(&'static str),
    /// What the request names does not exist. 404, with words the app can show.
    NotFound(String),
    /// The database failed. 500; the details go to the log, not the caller.
    Database(sqlx::Error),
    /// The catalog refused the question (422, with words the app can show), or failed to answer
    /// it (500; the details go to the log).
    Catalog(filament::catalog::Error),
}

impl From<filament::catalog::Error> for Failure {
    fn from(error: filament::catalog::Error) -> Self {
        Self::Catalog(error)
    }
}

impl From<sqlx::Error> for Failure {
    fn from(error: sqlx::Error) -> Self {
        Self::Database(error)
    }
}

impl From<SourceError> for Failure {
    fn from(error: SourceError) -> Self {
        match error {
            SourceError::Forbidden => Self::Forbidden,
            SourceError::Unavailable => Self::HomeAssistantSourceUnavailable,
            SourceError::Changed => Self::HomeAssistantSourceChanged,
        }
    }
}

impl From<JsonRejection> for Failure {
    fn from(rejection: JsonRejection) -> Self {
        Self::Unreadable(rejection.status(), rejection.body_text())
    }
}

impl IntoResponse for Failure {
    fn into_response(self) -> Response {
        let (status, message) = match self {
            Self::Forbidden => return StatusCode::FORBIDDEN.into_response(),
            Self::Ingress(status) => return crate::ingress::denied(status),
            Self::Unreadable(status, message) => (status, message),
            Self::Refused(message) => (StatusCode::UNPROCESSABLE_ENTITY, message),
            Self::Conflict(message) => (StatusCode::CONFLICT, message),
            Self::NetworkOverlap {
                code,
                overlap,
                message,
            } => {
                return (
                    StatusCode::CONFLICT,
                    Json(json!({ "error": message, "code": code, "overlap": overlap })),
                )
                    .into_response();
            }
            Self::TailscaleRead(failure) => {
                return (
                    StatusCode::UNPROCESSABLE_ENTITY,
                    Json(json!({ "error": failure.to_string(), "code": failure.code() })),
                )
                    .into_response();
            }
            Self::HomeAssistantSourceChanged => {
                return (
                    StatusCode::CONFLICT,
                    Json(json!({
                        "error": "The Home Assistant connection changed. Choose a device again.",
                        "code": "home_assistant_source_changed"
                    })),
                )
                    .into_response();
            }
            Self::HomeAssistantSourceUnavailable => {
                return (
                    StatusCode::SERVICE_UNAVAILABLE,
                    Json(json!({
                        "error": "The Home Assistant source is temporarily unavailable.",
                        "code": "home_assistant_source_unavailable"
                    })),
                )
                    .into_response();
            }
            Self::MachinesUnavailable => (
                StatusCode::SERVICE_UNAVAILABLE,
                "The printer service could not verify the current slot.".into(),
            ),
            Self::InventoryHistoryUnavailable => (
                StatusCode::SERVICE_UNAVAILABLE,
                "The service could not verify the latest inventory history. Try again after it recovers.".into(),
            ),
            Self::StalePlacementReview(message) => {
                return (
                    StatusCode::CONFLICT,
                    Json(json!({ "error": message, "code": "stale_placement_review" })),
                )
                    .into_response();
            }
            Self::NotFound(message) => (StatusCode::NOT_FOUND, message),
            Self::Catalog(filament::catalog::Error::Refused(message)) => {
                (StatusCode::UNPROCESSABLE_ENTITY, message)
            }
            Self::Catalog(error) => {
                tracing::error!(%error, "catalog request failed");
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "The filament service could not read its catalog.".to_string(),
                )
            }
            // Postgres ended one of two changes that waited on each other (deadlock_detected,
            // serialization_failure): nothing was stored, so the person tries again.
            Self::Database(error) if ended_by_postgres(&error) => (
                StatusCode::CONFLICT,
                "Another change to the same spools was happening. Try again.".to_string(),
            ),
            Self::Database(error) => {
                tracing::error!(%error, "database request failed");
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "The filament service could not reach its database.".to_string(),
                )
            }
        };
        (status, Json(json!({ "error": message }))).into_response()
    }
}

/// Whether Postgres ended the change because it waited on another (deadlock_detected,
/// serialization_failure).
fn ended_by_postgres(error: &sqlx::Error) -> bool {
    error
        .as_database_error()
        .and_then(|error| error.code())
        .is_some_and(|code| code == "40P01" || code == "40001")
}
