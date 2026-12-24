//! Classify matched routes, not the URL supplied by the browser. New
//! equipment endpoints require administration until classified otherwise.
use axum::extract::{MatchedPath, Request, State};
use axum::http::{HeaderMap, Method, StatusCode};
use axum::middleware::Next;
use axum::response::Response;
use uuid::Uuid;

use crate::app::AppState;
use crate::database::{Pool, Read, Transaction};
use crate::error::{ApiError, ApiResult, internal};
use crate::permissions::{Access, Action, GrantHold, JobControl, SessionCaller};

pub(crate) async fn authorize(
    State(state): State<AppState>,
    path: MatchedPath,
    mut request: Request,
    next: Next,
) -> ApiResult<Response> {
    let actor = state
        .current(request.headers())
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
    if !allowed && !actor.is_admin() {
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
        if state.current(&headers).await.ok().flatten().as_ref() != Some(&access) {
            return;
        }
    }
}

/// Until the queue supplies a verified submitter, a Member may operate
/// only a printer known to be idle or reporting a finished job.
pub(super) async fn hold_operation(
    caller: &SessionCaller,
    printer: Uuid,
    pool: &Pool,
) -> Result<Option<(Transaction<'static>, Access, GrantHold)>, sqlx::Error> {
    // Take Host's grant before reserving the Machines writer, as admin edits
    // do. The initial observation is not authorization to act on a later job.
    let job = observed_job(pool.into(), printer).await?;
    let Some((actor, grant)) = caller
        .hold(Action::Operate {
            machine: printer.into(),
            job,
        })
        .await?
    else {
        return Ok(None);
    };
    let mut tx = pool.begin().await?;
    if !actor.is_admin() && observed_job((&mut tx).into(), printer).await? != job {
        return Ok(None);
    }
    Ok(Some((tx, actor, grant)))
}

async fn observed_job(db: Read<'_, '_>, printer: Uuid) -> sqlx::Result<JobControl> {
    let state = super::store::observable_job_state(db, printer).await?;
    Ok(match state.as_deref() {
        Some("standby" | "complete" | "cancelled" | "error") => JobControl::Idle,
        _ => JobControl::Observed,
    })
}
