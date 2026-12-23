use axum::extract::{Query, State};
use axum::http::HeaderMap;
use axum::{Json, Router, routing::get};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{Action, AppState};
use crate::error::{ApiResult, internal};
use crate::permissions;

pub(crate) fn routes() -> Router<AppState> {
    Router::new().route("/api/production/queue", get(list))
}

#[derive(Deserialize)]
struct Page {
    #[serde(default)]
    after: i64,
}

/// Only operational fields cross the shared boundary. The request ID is
/// not a Projects file identifier, credential or download capability.
#[derive(Serialize, sqlx::FromRow)]
struct Entry {
    position: i64,
    submission_id: Uuid,
    id: Uuid,
    plate_number: Option<i64>,
    priority: i32,
    assigned_printer: Option<Uuid>,
    access_hold: bool,
    requested: i32,
    claimed: i64,
    claimed_printers: Vec<Uuid>,
    completed: i64,
    failed: i64,
    cancelled: i64,
    rejected: i64,
    remaining: i64,
    unclaimed: i64,
    needs_replacement: i64,
}

async fn list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(page): Query<Page>,
) -> ApiResult<Json<Vec<Entry>>> {
    let mut tx = begin_view(&state, &headers).await?;
    let entries = sqlx::query_as(
        "select r.position,r.submission_id,r.id,r.plate_number,r.priority,r.assigned_printer,
                p.id is null as access_hold, r.copies as requested,
                j.claimed,j.claimed_printers,j.completed,j.failed,j.cancelled,j.rejected,
                r.copies-j.completed as remaining,
                r.copies-j.originals as unclaimed,
                j.originals-j.completed-j.claimed as needs_replacement
         from production_requests r
         join production_submissions s on s.id=r.submission_id
         left join profiles p on p.id=s.submitter and not p.suspended
                             and p.access_version=s.grant_version
         cross join lateral (
             select count(*) filter(where replaces is null) as originals,
                    count(*) filter(where outcome is null) as claimed,
                    coalesce(array_agg(printer_id order by printer_id)
                        filter(where outcome is null), '{}') as claimed_printers,
                    count(*) filter(where outcome='failed') as failed,
                    count(*) filter(where outcome='cancelled') as cancelled,
                    count(*) filter(where outcome='rejected') as rejected,
                    count(*) filter(where outcome='accepted') as completed
             from production_jobs where request_id=r.id
         ) j
         where r.position > $1 order by r.position limit 50",
    )
    .bind(page.after)
    .fetch_all(&mut *tx)
    .await
    .map_err(internal("read production queue"))?;
    Ok(Json(entries))
}

async fn begin_view(
    state: &AppState,
    headers: &HeaderMap,
) -> ApiResult<sqlx::PgTransaction<'static>> {
    let caller =
        state
            .identity
            .legacy_session(headers)
            .await
            .ok_or(crate::error::ApiError::Status(
                axum::http::StatusCode::UNAUTHORIZED,
            ))?;
    let mut tx = state
        .pool
        .begin()
        .await
        .map_err(internal("check permissions"))?;
    if !permissions::hold(&mut tx, &caller, Action::ViewProduction)
        .await
        .map_err(internal("hold permission"))?
    {
        return Err(crate::error::ApiError::Status(
            axum::http::StatusCode::FORBIDDEN,
        ));
    }
    Ok(tx)
}
