//! Only the session may replace the private webcam list. Only a printer
//! edit may change which source the workshop is allowed to use.

use sqlx::{PgConnection, PgPool, types::Json};
use uuid::Uuid;

use super::Connection;
use crate::error::{ApiError, ApiResult, internal};
use crate::printers::{inputs::CameraEdit, moonraker::webcams::Webcam};

/// Called after the insert/update has locked this printer. A disappeared
/// selection can be kept, but cannot be newly selected from a stale form.
pub(in crate::printers) async fn save_camera(
    db: &mut PgConnection,
    id: Uuid,
    change: CameraEdit,
) -> ApiResult<()> {
    let (source, url) = match &change {
        CameraEdit::Custom(url) => ("disabled", Some(url.as_str())),
        CameraEdit::Select(source) => (source.as_str(), None),
        CameraEdit::KeepCustom => {
            let saved: bool =
                sqlx::query_scalar("select camera_url is not null from printers where id=$1")
                    .bind(id)
                    .fetch_one(db)
                    .await
                    .map_err(internal("saved camera"))?;
            return saved.then_some(()).ok_or(ApiError::Refused("camera"));
        }
    };
    let changed = sqlx::query(
        "update printers set camera_source = $2, camera_url = $3
         where id = $1 and ($4::text is null or camera_source = $2 or exists (
             select from jsonb_array_elements(webcams) as device
             where device->>'uid' = $4 and device->>'enabled' = 'true'
               and (device->>'url' is not null or device->>'signaling' is not null)
         ))",
    )
    .bind(id)
    .bind(source)
    .bind(url)
    .bind(source.strip_prefix("uid:"))
    .execute(db)
    .await
    .map_err(internal("save camera selection"))?;
    (changed.rows_affected() == 1)
        .then_some(())
        .ok_or(ApiError::Refused("camera"))
}

/// Never open a discovered target from a previous run before confirming it.
pub(in crate::printers) async fn reset_webcams(pool: &PgPool) -> sqlx::Result<()> {
    sqlx::query("update printers set webcams = null where webcams is not null")
        .execute(pool)
        .await?;
    Ok(())
}

/// Keep Automatic stable across list reordering and transient errors. A
/// failed read withdraws old URLs but does not forget the preferred UID.
pub(in crate::printers) async fn record_webcams(
    pool: &PgPool,
    printer: &Connection,
    report: Option<Vec<Webcam>>,
) -> sqlx::Result<()> {
    let playable: Vec<_> = report
        .iter()
        .flatten()
        .filter(|camera| camera.playable())
        .map(|camera| camera.uid.as_str())
        .collect();
    sqlx::query(
        "update printers set webcams = $3, webcam_revision = gen_random_uuid(),
             automatic_camera = case when $3::jsonb is null or automatic_camera = any($4::text[])
                                     then automatic_camera else $4[1] end
         where id = $1 and connection_revision = $2 and address is not null
           and webcams is distinct from $3",
    )
    .bind(printer.id)
    .bind(printer.revision)
    .bind(report.as_ref().map(Json))
    .bind(playable)
    .execute(pool)
    .await?;
    Ok(())
}
