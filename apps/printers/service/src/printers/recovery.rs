//! Explicit operator actions on the current printer fault. No wire parameters come from callers.

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::routing::get;
use axum::{Json, Router};
use prism3d_contracts::host::identity_v1::{Admission, IdentityError};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::app::AppState;
use crate::error::{ApiError, ApiResult};
use crate::permissions::{Action as Permission, JobControl, SessionCaller};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Action {
    RefillResume,
    FixedResume,
    ExtrudedContinue,
    RetryFeeding,
    RetryFixed,
    ContinueFeeding,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Request {
    pub offer: Uuid,
    pub action: Action,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub(super) enum View {
    Unavailable,
    Offered {
        code: String,
        offer: Uuid,
        actions: &'static [Action],
    },
    Pending(AttemptView),
    NotConfirmed(AttemptView),
    Resumed(AttemptView),
    Changed(AttemptView),
    Rejected(AttemptView),
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub(super) struct AttemptView {
    pub code: String,
    pub offer: Uuid,
    pub action: Action,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Error {
    NotWatched,
    Stale,
    Denied,
    Unreachable,
    Database,
}

fn api_error(error: Error) -> ApiError {
    match error {
        Error::NotWatched => ApiError::Status(StatusCode::NOT_FOUND),
        Error::Denied => ApiError::Status(StatusCode::FORBIDDEN),
        Error::Stale => ApiError::Conflict("recovery_changed"),
        Error::Unreachable => ApiError::Unavailable("unreachable"),
        Error::Database => ApiError::Unavailable("permissions_unavailable"),
    }
}

#[derive(Deserialize)]
struct Read {
    #[serde(default)]
    refresh: bool,
}

pub(super) fn routes() -> Router<AppState> {
    Router::new().route("/api/printers/{id}/recovery", get(status).post(send))
}

type Reply = ([(header::HeaderName, &'static str); 1], Json<View>);

fn reply(view: View) -> Reply {
    ([(header::CACHE_CONTROL, "private, no-store")], Json(view))
}

async fn status(
    State(state): State<AppState>,
    Path(printer): Path<Uuid>,
    Query(read): Query<Read>,
    headers: HeaderMap,
) -> ApiResult<Reply> {
    observed_print_caller(&state, &headers, printer).await?;
    state
        .sessions
        .recovery(printer, read.refresh)
        .await
        .map(reply)
        .map_err(api_error)
}

async fn send(
    State(state): State<AppState>,
    Path(printer): Path<Uuid>,
    headers: HeaderMap,
    Json(request): Json<Request>,
) -> ApiResult<Reply> {
    let caller = observed_print_caller(&state, &headers, printer).await?;
    state
        .sessions
        .recover(printer, caller, request)
        .await
        .map(reply)
        .map_err(api_error)
}

async fn observed_print_caller(
    state: &AppState,
    headers: &HeaderMap,
    printer: Uuid,
) -> ApiResult<SessionCaller> {
    let caller = state
        .current_session(headers)
        .await
        .ok_or(ApiError::Status(StatusCode::UNAUTHORIZED))?;
    // Reject unauthorized requests before asking the session to probe the printer.
    let permit = Permission::Operate {
        machine: printer.into(),
        job: JobControl::Observed,
    };
    check_permission(caller.check(permit).await)?;
    Ok(caller)
}

fn check_permission(decision: Result<Admission, IdentityError>) -> ApiResult<()> {
    match decision {
        Ok(Admission::Profile(_)) => Ok(()),
        Err(IdentityError::Unavailable) => Err(ApiError::internal(
            "recovery permission",
            "Host unavailable",
        )),
        Ok(Admission::Guest) | Err(IdentityError::NotAdmitted | IdentityError::Forbidden) => {
            Err(ApiError::Status(StatusCode::FORBIDDEN))
        }
    }
}

#[cfg(test)]
mod tests {
    use axum::response::IntoResponse;

    use super::*;

    #[test]
    fn recovery_distinguishes_denied_authority_from_host_unavailability() {
        for (decision, status) in [
            (Ok(Admission::Guest), StatusCode::FORBIDDEN),
            (Err(IdentityError::Forbidden), StatusCode::FORBIDDEN),
            (Err(IdentityError::NotAdmitted), StatusCode::FORBIDDEN),
            (
                Err(IdentityError::Unavailable),
                StatusCode::INTERNAL_SERVER_ERROR,
            ),
        ] {
            let response = check_permission(decision).unwrap_err().into_response();
            assert_eq!(response.status(), status);
        }
    }

    #[tokio::test]
    async fn a_failed_dispatch_fence_reports_unavailable_permissions() {
        let response = api_error(Error::Database).into_response();
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        let bytes = axum::body::to_bytes(response.into_body(), 1024)
            .await
            .unwrap();
        let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(body["error"], "permissions_unavailable");
    }
}
