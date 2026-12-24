//! Only the session may replace the private webcam list. Only a printer
//! edit may change which source the workshop is allowed to use.

use sea_query::{Expr, ExprTrait, PostgresQueryBuilder, Query, extension::postgres::PgFunc};
use sea_query_sqlx::SqlxBinder;
use sqlx::{AssertSqlSafe, PgConnection, PgPool};
use uuid::Uuid;

use super::{Connection, PRINTERS};
use crate::error::{ApiError, ApiResult, internal};
use crate::postgres::{first_text_element, is_distinct_from, json, selectable_webcam, uuid};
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
    let (sql, args) = Query::select()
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
        .build_sqlx(PostgresQueryBuilder);
    let mut selection: Selection = sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_one(&mut *db)
        .await
        .map_err(internal("saved camera"))?;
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
            Expr::case(changed_primary, uuid()).finally(Expr::col("camera_revision")),
        )
        .value(
            "still_revision",
            Expr::case(changed_still, uuid()).finally(Expr::col("still_revision")),
        )
        .and_where(Expr::col("id").eq(id));
    if let Some(uid) = source.strip_prefix("uid:") {
        update.and_where(
            Expr::col("camera_source")
                .eq(source.as_str())
                .or(Expr::exists(selectable_webcam(uid))),
        );
    }
    let (sql, args) = update.build_sqlx(PostgresQueryBuilder);
    let changed = sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(db)
        .await
        .map_err(internal("save camera selection"))?;
    (changed.rows_affected() == 1)
        .then_some(())
        .ok_or(ApiError::Refused("camera"))
}

/// Recheck a pending finish photo under the configuration lock before publishing it.
pub(in crate::printers) async fn still_current(pool: &PgPool, id: Uuid, revision: Uuid) -> bool {
    let current = Query::select()
        .expr(1)
        .from(PRINTERS)
        .and_where(Expr::col("id").eq(id))
        .and_where(Expr::col("still_revision").eq(revision))
        .and_where(Expr::col("address").is_not_null())
        .take();
    let (sql, args) = Query::select()
        .expr(Expr::exists(current))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_one(pool)
        .await
        .unwrap_or(false)
}

/// Never open a discovered target from a previous run before confirming it.
pub(in crate::printers) async fn reset_webcams(pool: &PgPool) -> sqlx::Result<()> {
    let (sql, args) = Query::update()
        .table(PRINTERS)
        .value("webcams", Expr::null())
        .and_where(Expr::col("webcams").is_not_null())
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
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
        .map(|camera| camera.uid.clone())
        .collect();
    let camera = Expr::col("automatic_camera");
    let playable = Expr::val(playable);
    let mut update = Query::update();
    if report.is_some() {
        update.value(
            "automatic_camera",
            Expr::case(camera.clone().eq(PgFunc::any(playable.clone())), camera)
                .finally(first_text_element(playable)),
        );
    }
    let report = Expr::val(report.map(json).transpose()?);
    let (sql, args) = update
        .table(PRINTERS)
        .value("webcams", report.clone())
        .value("webcam_revision", uuid())
        .and_where(Expr::col("id").eq(printer.id))
        .and_where(Expr::col("connection_revision").eq(printer.revision))
        .and_where(Expr::col("address").is_not_null())
        .and_where(is_distinct_from(Expr::col("webcams"), report))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(pool)
        .await?;
    Ok(())
}
