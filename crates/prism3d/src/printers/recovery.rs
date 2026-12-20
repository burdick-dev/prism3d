//! Explicit operator actions on the current printer fault. No wire parameters come from callers.

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::routing::get;
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::app::AppState;
use crate::error::{ApiError, ApiResult};
use crate::sign_in::permissions;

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
    permissions::observed_print_caller(&state, &headers, printer).await?;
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
    let caller = permissions::observed_print_caller(&state, &headers, printer).await?;
    state
        .sessions
        .recover(printer, caller, request)
        .await
        .map(reply)
        .map_err(api_error)
}
