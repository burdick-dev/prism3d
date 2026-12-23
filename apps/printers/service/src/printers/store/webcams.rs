//! Only the session may replace the private webcam list. Only a printer
//! edit may change which source the workshop is allowed to use.

use sqlx::{PgConnection, PgPool, types::Json};
use uuid::Uuid;

use super::Connection;
use crate::error::{ApiError, ApiResult, internal};
use crate::printers::camera::{External, Format};
use crate::printers::inputs::{CameraEdit, Primary};
use crate::printers::moonraker::webcams::Webcam;

#[derive(sqlx::FromRow)]
struct Selection {
    camera_source: String,
    #[sqlx(flatten)]
    external: External,
}

impl Selection {
    fn apply(&mut self, edit: CameraEdit) -> ApiResult<()> {
        if let Some(primary) = edit.primary {
            self.select(primary)?;
        }
        self.external.set_format(edit.kind, edit.snapshot)?;
        if edit.moonraker
            && self.camera_source == "disabled"
            && self.external.camera_url.is_none()
            && self.external.snapshot_url.is_some()
        {
            return Err(ApiError::Refused("camera"));
        }
        Ok(())
    }

    fn select(&mut self, primary: Primary) -> ApiResult<()> {
        let external = &mut self.external;
        match primary {
            Primary::Custom(url) => {
                self.camera_source = "disabled".into();
                external.camera_url = Some(url.into());
                external.camera_kind = Format::Auto;
                external.snapshot_url = None;
            }
            Primary::Select(source) => {
                if external.camera_url.is_some()
                    || self.camera_source != source
                    || source == "disabled"
                {
                    external.snapshot_url = None;
                }
                self.camera_source = source;
                external.camera_url = None;
                external.camera_kind = Format::Auto;
            }
            Primary::KeepCustom => {
                if external.camera_url.is_none() {
                    return Err(ApiError::Refused("camera"));
                }
            }
        }
        Ok(())
    }
}

/// Called after the insert/update has locked this printer. A disappeared
/// selection can be kept, but cannot be newly selected from a stale form.
pub(in crate::printers) async fn save_camera(
    db: &mut PgConnection,
    id: Uuid,
    change: CameraEdit,
) -> ApiResult<()> {
    let mut selection = sqlx::query_as::<_, Selection>(
        "select camera_source, camera_url, camera_kind, snapshot_url, camera_revision, still_revision
         from printers where id=$1",
    )
    .bind(id)
    .fetch_one(&mut *db)
    .await
    .map_err(internal("saved camera"))?;
    selection.apply(change)?;
    let source = selection.camera_source;
    let external = selection.external;
    let changed = sqlx::query(
        "update printers set camera_source = $2, camera_url = $3, camera_kind = $5, snapshot_url = $6,
             camera_revision = case when (camera_source, camera_url, camera_kind) is distinct from ($2, $3, $5)
                                    then gen_random_uuid() else camera_revision end,
             still_revision = case when (camera_source, camera_url, camera_kind, snapshot_url)
                                       is distinct from ($2, $3, $5, $6)
                                   then gen_random_uuid() else still_revision end
         where id = $1 and ($4::text is null or camera_source = $2 or exists (
             select from jsonb_array_elements(webcams) as device
             where device->>'uid' = $4 and device->>'enabled' = 'true'
               and (device->>'url' is not null or device->>'signaling' is not null)
         ))",
    )
    .bind(id)
    .bind(&source)
    .bind(external.camera_url)
    .bind(source.strip_prefix("uid:"))
    .bind(external.camera_kind)
    .bind(external.snapshot_url)
    .execute(db)
    .await
    .map_err(internal("save camera selection"))?;
    (changed.rows_affected() == 1)
        .then_some(())
        .ok_or(ApiError::Refused("camera"))
}

/// Recheck a pending finish photo under the configuration lock before publishing it.
pub(in crate::printers) async fn still_current(pool: &PgPool, id: Uuid, revision: Uuid) -> bool {
    sqlx::query_scalar("select exists(select from printers where id=$1 and still_revision=$2 and address is not null)")
        .bind(id)
        .bind(revision)
        .fetch_one(pool)
        .await
        .unwrap_or(false)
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
