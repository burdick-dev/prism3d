//! Opt-in recording of observed jobs. A printer session never waits for a
//! camera, FTPS transfer or video encoder to finish.
mod capture;
mod edits;
mod encode;
mod library;
mod native;
mod worker;

use axum::Router;
use sqlx::PgConnection;
use uuid::Uuid;

use crate::app::AppState;

pub(super) use capture::Recorder;
pub use worker::run_timelapses;

const MAX_VIDEO: usize = 128 * 1024 * 1024;

pub(super) fn routes() -> Router<AppState> {
    library::routes()
        .merge(edits::routes())
        .merge(native::routes())
}

/// Snapshot the workshop decision when the printer accepts the job. Neither
/// a reconnect nor a preference edit can enable recording halfway through.
pub(super) async fn open(db: &mut PgConnection, job: Uuid) -> sqlx::Result<bool> {
    let layers = sqlx::query_scalar(
        r"insert into timelapses
            (id, job_id, printer_id, printer_name, name, kind, state, still_revision, rotation)
          select j.id, j.id, p.id, p.name,
                 coalesce(nullif(regexp_replace(j.name, '^.*[/\\]', ''), ''), 'Untitled print'),
                 p.timelapse_mode, 'capturing', p.still_revision, coalesce(p.camera_rotation,0)
          from jobs j join printers p on j.printer_id=p.id and j.observed_binding=p.connection_revision
          where j.id=$1 and (p.timelapse_mode='layers' or
                            (p.timelapse_mode='bambu' and p.protocol='bambu'))
          returning kind='layers'",
    )
    .bind(job)
    .fetch_optional(db)
    .await?;
    Ok(layers.unwrap_or(false))
}
