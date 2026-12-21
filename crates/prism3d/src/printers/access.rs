//! Classify matched routes, not the URL supplied by the browser. New
//! equipment endpoints require administration until classified otherwise.
use axum::extract::{MatchedPath, Request, State};
use axum::http::{HeaderMap, Method, StatusCode};
use axum::middleware::Next;
use axum::response::Response;
use uuid::Uuid;

use crate::app::AppState;
use crate::error::{ApiError, ApiResult, internal};
use crate::permissions::{self, Access, Action, Job};

pub(crate) async fn authorize(
    State(state): State<AppState>,
    path: MatchedPath,
    mut request: Request,
    next: Next,
) -> ApiResult<Response> {
    let actor = permissions::current(&state, request.headers())
        .await
        .map_err(internal("equipment access"))?
        .ok_or(ApiError::Status(StatusCode::UNAUTHORIZED))?;
    let route = path.as_str();
    let allowed = match *request.method() {
        Method::GET | Method::HEAD => matches!(
            route,
            "/api/printers"
                | "/api/printer-models"
                | "/api/printers/events"
                | "/api/printers/{id}/history"
                | "/api/printers/{id}/finish-photo"
                | "/api/printers/{id}/plate-image"
                | "/api/printers/{id}/camera/stream"
                | "/api/printers/{id}/camera/mjpeg"
                | "/api/printers/{id}/camera/failure"
                | "/api/printers/{id}/camera/snapshot"
                | "/api/home-assistant/power/readings"
        ),
        Method::POST if route == "/api/home-assistant/climate/readings" => true,
        // Each handler rechecks the specific printer before its effect.
        Method::POST
            if matches!(
                route,
                "/api/printers/{id}/controls" | "/api/printers/{id}/plate-cleared"
            ) =>
        {
            !matches!(actor, Access::Guest)
        }
        _ => false,
    };
    if !allowed && !actor.allows(Action::Administer) {
        return Err(ApiError::Status(if matches!(actor, Access::Guest) {
            StatusCode::UNAUTHORIZED
        } else {
            StatusCode::FORBIDDEN
        }));
    }
    request.extensions_mut().insert(actor);
    Ok(next.run(request).await)
}

/// Bound a stream's authorization lifetime, including quiet camera feeds.
pub(super) async fn revoked(state: AppState, headers: HeaderMap, access: Access) {
    loop {
        tokio::time::sleep(std::time::Duration::from_secs(10)).await;
        if permissions::current(&state, &headers)
            .await
            .ok()
            .flatten()
            .as_ref()
            != Some(&access)
        {
            return;
        }
    }
}

/// Until the queue supplies a verified submitter, a Member may operate
/// only a printer known to be idle or reporting a finished job.
pub(super) async fn hold_operation(
    caller: &crate::sign_in::AuthenticatedSession,
    printer: Uuid,
    db: &mut sqlx::PgConnection,
) -> Result<Option<Access>, sqlx::Error> {
    let job_state: Option<String> = sqlx::query_scalar(
        "select job_state from printers where id=$1 and status <> 'unavailable'",
    )
    .bind(printer)
    .fetch_optional(&mut *db)
    .await?
    .flatten();
    let job = match job_state.as_deref() {
        Some("standby" | "complete" | "cancelled" | "error") => Job::Idle,
        _ => Job::Observed,
    };
    permissions::hold_grant(db, caller, Action::Operate { printer, job }).await
}
