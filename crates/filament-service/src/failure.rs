//! How a request that cannot be done is answered.

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::response::Response;
use serde_json::json;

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
    /// 409 with a code telling Settings to reload the Home Assistant picker.
    HomeAssistantSourceChanged,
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

#[cfg(test)]
mod tests {
    use std::borrow::Cow;
    use std::fmt;

    use axum::http::StatusCode;
    use axum::response::IntoResponse;
    use sqlx::error::DatabaseError;
    use sqlx::error::ErrorKind;

    use super::Failure;

    #[derive(Debug)]
    struct Coded(&'static str);

    impl fmt::Display for Coded {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(f, "database error {}", self.0)
        }
    }

    impl std::error::Error for Coded {}

    impl DatabaseError for Coded {
        fn message(&self) -> &str {
            "database error"
        }
        fn code(&self) -> Option<Cow<'_, str>> {
            Some(Cow::Borrowed(self.0))
        }
        fn as_error(&self) -> &(dyn std::error::Error + Send + Sync + 'static) {
            self
        }
        fn as_error_mut(&mut self) -> &mut (dyn std::error::Error + Send + Sync + 'static) {
            self
        }
        fn into_error(self: Box<Self>) -> Box<dyn std::error::Error + Send + Sync + 'static> {
            self
        }
        fn kind(&self) -> ErrorKind {
            ErrorKind::Other
        }
    }

    fn status(code: &'static str) -> StatusCode {
        Failure::Database(sqlx::Error::Database(Box::new(Coded(code))))
            .into_response()
            .status()
    }

    #[test]
    fn a_change_postgres_ended_for_waiting_on_another_is_a_conflict_and_others_are_errors() {
        assert_eq!(status("40P01"), StatusCode::CONFLICT);
        assert_eq!(status("40001"), StatusCode::CONFLICT);
        assert_eq!(status("23505"), StatusCode::INTERNAL_SERVER_ERROR);
    }
}
