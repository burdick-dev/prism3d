//! Only the session may replace the private webcam list. Only a printer
//! edit may change which source the workshop is allowed to use.

use sea_query::{Expr, ExprTrait, Func, Query, SelectStatement};
use uuid::Uuid;

use super::{Connection, PRINTERS};
use crate::database::{Engine, Pool, Transaction, expressions::uuid, query_pool, query_tx};
use crate::error::{ApiError, ApiResult, internal};
use crate::postgres::{is_distinct_from, json};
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
    db: &mut Transaction<'_>,
    id: Uuid,
    change: CameraEdit,
) -> ApiResult<()> {
    let engine = db.engine();
    let camera = Query::select()
        .columns([
            "camera_source",
            "camera_url",
            "camera_kind",
            "snapshot_url",
            "camera_revision",
            "still_revision",
        ])
        .from(PRINTERS)
        .and_where(Expr::col("id").eq(id))
        .take();
    let mut selection: Selection =
        query_tx!(&mut *db, camera, query_as_with, fetch_one).map_err(internal("saved camera"))?;
    selection.apply(change)?;
    let source = selection.camera_source;
    let external = selection.external;
    let kind = match external.camera_kind {
        Format::Auto => "auto",
        Format::Mjpeg => "mjpeg",
        Format::Snapshot => "snapshot",
    };
    let changed_primary = is_distinct_from(Expr::col("camera_source"), source.as_str())
        .or(is_distinct_from(
            Expr::col("camera_url"),
            external.camera_url.as_deref(),
        ))
        .or(is_distinct_from(Expr::col("camera_kind"), kind));
    let changed_still = changed_primary.clone().or(is_distinct_from(
        Expr::col("snapshot_url"),
        external.snapshot_url.as_deref(),
    ));
    let mut update = Query::update();
    update
        .table(PRINTERS)
        .value("camera_source", source.as_str())
        .value("camera_url", external.camera_url)
        .value("camera_kind", kind)
        .value("snapshot_url", external.snapshot_url)
        .value(
            "camera_revision",
            Expr::case(changed_primary, uuid(engine)).finally(Expr::col("camera_revision")),
        )
        .value(
            "still_revision",
            Expr::case(changed_still, uuid(engine)).finally(Expr::col("still_revision")),
        )
        .and_where(Expr::col("id").eq(id));
    if let Some(uid) = source.strip_prefix("uid:") {
        update.and_where(
            Expr::col("camera_source")
                .eq(source.as_str())
                .or(Expr::exists(selectable_webcam(engine, uid))),
        );
    }
    let changed =
        query_tx!(db, update, query_with, execute).map_err(internal("save camera selection"))?;
    (changed.rows_affected() == 1)
        .then_some(())
        .ok_or(ApiError::Refused("camera"))
}

fn selectable_webcam(engine: Engine, uid: &str) -> SelectStatement {
    if engine == Engine::Postgres {
        return crate::postgres::selectable_webcam(uid);
    }
    let enabled = Expr::cust("\"device\".\"value\" -> '$.enabled'");
    let uid_col = Expr::cust("\"device\".\"value\" ->> '$.uid'");
    let url = Expr::cust("\"device\".\"value\" ->> '$.url'");
    let signaling = Expr::cust("\"device\".\"value\" ->> '$.signaling'");
    Query::select()
        .expr(1)
        .from_function(Func::cust("json_each").arg(Expr::col("webcams")), "device")
        .and_where(uid_col.eq(uid))
        .and_where(enabled.is_in(["true", "\"true\""]))
        .and_where(url.is_not_null().or(signaling.is_not_null()))
        .take()
}

/// Recheck a pending finish photo under the configuration lock before publishing it.
pub(in crate::printers) async fn still_current(pool: &Pool, id: Uuid, revision: Uuid) -> bool {
    let current = Query::select()
        .expr(1)
        .from(PRINTERS)
        .and_where(Expr::col("id").eq(id))
        .and_where(Expr::col("still_revision").eq(revision))
        .and_where(Expr::col("address").is_not_null())
        .take();
    query_pool!(
        pool,
        Query::select().expr(Expr::exists(current)),
        query_scalar_with,
        fetch_one
    )
    .unwrap_or(false)
}

/// Never open a discovered target from a previous run before confirming it.
pub(in crate::printers) async fn reset_webcams(pool: &Pool) -> sqlx::Result<()> {
    let reset = Query::update()
        .table(PRINTERS)
        .value("webcams", Expr::null())
        .and_where(Expr::col("webcams").is_not_null())
        .take();
    query_pool!(pool, reset, query_with, execute).map(drop)
}

/// Keep Automatic stable across list reordering and transient errors. A
/// failed read withdraws old URLs but does not forget the preferred UID.
pub(in crate::printers) async fn record_webcams(
    pool: &Pool,
    printer: &Connection,
    report: Option<Vec<Webcam>>,
) -> sqlx::Result<()> {
    let playable: Vec<_> = report
        .iter()
        .flatten()
        .filter(|camera| camera.playable())
        .map(|camera| camera.uid.as_str())
        .collect();
    let camera = Expr::col("automatic_camera");
    let mut update = Query::update();
    if report.is_some() {
        update.value(
            "automatic_camera",
            Expr::case(camera.clone().is_in(playable.iter().copied()), camera)
                .finally(playable.first().copied()),
        );
    }
    let report = Expr::val(report.map(json).transpose()?);
    let update = update
        .table(PRINTERS)
        .value("webcams", report.clone())
        .value("webcam_revision", uuid(pool.engine()))
        .and_where(Expr::col("id").eq(printer.id))
        .and_where(Expr::col("connection_revision").eq(printer.revision))
        .and_where(Expr::col("address").is_not_null())
        .and_where(is_distinct_from(Expr::col("webcams"), report))
        .take();
    query_pool!(pool, update, query_with, execute).map(drop)
}

#[cfg(test)]
mod tests;
