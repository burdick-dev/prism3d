//! The `printers` table. Handlers and sessions read and write printers only through here.

use sea_query::{Expr, ExprTrait, Func, LockType, PostgresQueryBuilder, Query, UpdateStatement};
use sea_query_sqlx::SqlxBinder;
use sqlx::{AssertSqlSafe, PgExecutor, PgPool};
use uuid::Uuid;

mod connection;
mod creation;
mod observation;
mod poll;
mod view;
mod webcams;

#[cfg(test)]
mod tests;

pub(super) use connection::manual_for;
pub(super) use connection::session_is_current;
pub use connection::{Connection, connection, connections};
pub use creation::NewPrinter;
pub(super) use creation::prusalink_match;
pub(super) use observation::{record_mode, reset_modes};

pub(super) use poll::record;
pub use view::{Printer, list, printer};
pub(super) use webcams::{record_webcams, reset_webcams, save_camera, still_current};

use super::protocol::{DeveloperMode, Target};
use crate::postgres::{epoch, is_distinct_from, is_not_distinct_from, without_connection_details};

const PRINTERS: &str = "printers";

#[derive(sqlx::FromRow)]
pub struct Binding {
    pub revision: Uuid,
    pub model: Option<String>,
    pub bed_revision: Uuid,
}

/// Start timing any open door from this job, discard the previous advisory
/// and snapshot the Admin's opt-in before any preparation step arrives.
pub(super) async fn begin_job(
    db: &mut sqlx::PgConnection,
    printer: Uuid,
) -> sqlx::Result<Option<Uuid>> {
    let (sql, args) = Query::update()
        .table(PRINTERS)
        .value(
            "door_opened_at",
            Expr::case(
                Expr::col("door_opened_at").is_not_null(),
                Expr::current_timestamp(),
            )
            .finally(Expr::null()),
        )
        .value("preparation_job", Expr::null())
        .value("preparation_result", Expr::null())
        .and_where(Expr::col("id").eq(printer))
        .returning(
            Query::returning().expr(
                Expr::case(
                    Expr::col("pre_print_enabled").and(Expr::col("protocol").eq("bambu")),
                    Expr::col("plate_check_revision"),
                )
                .finally(Expr::null()),
            ),
        )
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_one(db)
        .await
}

/// A production reservation cannot displace observed work. This snapshot
/// is not a live preflight and never authorizes a physical start.
pub async fn lock_idle(db: &mut sqlx::PgConnection, id: Uuid) -> sqlx::Result<Option<Binding>> {
    let (sql, args) = Query::select()
        .expr_as(Expr::col("connection_revision"), "revision")
        .columns(["model", "bed_revision"])
        .from(PRINTERS)
        .and_where(Expr::col("id").eq(id))
        .and_where(Expr::col("address").is_not_null())
        .and_where(Expr::col("status").eq("connected"))
        .and_where(Expr::col("job_state").eq("standby"))
        .lock(LockType::Share)
        .build_sqlx(PostgresQueryBuilder);
    let idle: Option<Binding> = sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_optional(&mut *db)
        .await?;
    if idle.is_none() {
        return Ok(None);
    }
    let open_job = Query::select()
        .expr(1)
        .from("jobs")
        .and_where(Expr::col("printer_id").eq(id))
        .and_where(Expr::col("ended_at").is_null())
        .take();
    let (sql, args) = Query::select()
        .expr(Expr::not_exists(open_job))
        .build_sqlx(PostgresQueryBuilder);
    let available: bool = sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_one(db)
        .await?;
    Ok(idle.filter(|_| available))
}

pub(super) async fn observable_job_state(
    db: &mut sqlx::PgConnection,
    printer: Uuid,
) -> sqlx::Result<Option<String>> {
    let (sql, args) = Query::select()
        .column("job_state")
        .from(PRINTERS)
        .and_where(Expr::col("id").eq(printer))
        .and_where(Expr::col("status").ne("unavailable"))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_optional(db)
        .await
        .map(Option::flatten)
}

/// What an edit saves.
pub(super) struct Changes<'a> {
    pub name: &'a str,
    /// `None` keeps the saved location; `Some(None)` clears it.
    pub location: Option<Option<&'a str>>,
    pub model: &'a super::Model,
    pub target: Target<'a>,
    /// Reached at a new address, key, or serial: perhaps another machine.
    pub reconnect: bool,
    pub camera: Option<super::inputs::CameraEdit>,
    /// `None` keeps the override; `Some(None)` restores the camera default.
    pub camera_rotation: Option<Option<i16>>,
    /// The revision whose credentials were used and, if restarting, the new session's revision.
    pub revision: Uuid,
    pub restart_as: Option<Uuid>,
    /// A probe of the saved binding may not replace an observation that arrived during it.
    pub observed_bambu_version: Option<i64>,
    pub developer_mode: Option<DeveloperMode>,
    /// `None` keeps consent only at the same revision. `Some(false)` withdraws it.
    pub bambu_manual: Option<bool>,
}

/// Saves a changed printer in one statement, so a save happens whole or not at all. A printer
/// that may be another machine has the fans and air duct read from the old one forgotten until
/// it reports.
/// A Manual grant for the same binding must agree with the live mode, not just the probe.
/// A replacement without a permission decision cannot inherit consent: the outgoing reader may
/// be waiting to record a conclusive observation that would revoke it.
pub(super) async fn update(
    db: impl PgExecutor<'_>,
    id: Uuid,
    changes: Changes<'_>,
) -> sqlx::Result<bool> {
    let mut update = Query::update();
    update
        .table(PRINTERS)
        .value("name", changes.name.trim())
        .value("model", changes.model.id)
        .value("address", changes.target.address)
        .value("access_token", changes.target.secret)
        .value("access_user", changes.target.username)
        .value("serial", changes.target.serial)
        .and_where(Expr::col("id").eq(id))
        .and_where(Expr::col("connection_revision").eq(changes.revision))
        .and_where(Expr::col("address").is_not_null());
    if !changes.reconnect && changes.bambu_manual == Some(true) {
        update.and_where(Expr::col("developer_mode").eq("unverified"));
    }
    if let Some(version) = changes.observed_bambu_version {
        update.and_where(Expr::col("bambu_observation_version").eq(version));
    }
    if let Some(location) = changes.location {
        update.value("location", location);
    }
    if let Some(rotation) = changes.camera_rotation {
        update.value("camera_rotation", rotation);
    }
    assign_connection_evidence(&mut update, &changes);
    let (sql, args) = update.build_sqlx(PostgresQueryBuilder);
    let done = sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(db)
        .await?;
    Ok(done.rows_affected() > 0)
}

fn assign_connection_evidence(update: &mut UpdateStatement, changes: &Changes<'_>) {
    if changes.reconnect {
        for column in [
            "prusa_hardware",
            "details",
            "errors",
            "door_opened_at",
            "automatic_camera",
        ] {
            update.value(column, Expr::null());
        }
    } else {
        let details = Expr::col("details");
        update.value(
            "details",
            Expr::case(
                is_distinct_from(Expr::col("model"), changes.model.id),
                without_connection_details(details.clone()),
            )
            .finally(details),
        );
    }
    if let Some(restart) = changes.restart_as {
        update
            .value("connection_revision", restart)
            .value("snapmaker_hardware", Expr::null())
            .value("webcams", Expr::null());
    }
    if let Some(mode) = changes.developer_mode {
        update.value("developer_mode", mode.as_str());
    }
    if let Some(manual) = changes.bambu_manual.or(changes.restart_as.map(|_| false)) {
        update.value("bambu_manual", manual);
    }
}

/// A saved printer's camera address, if it has one.
pub(super) async fn camera(pool: &PgPool, id: Uuid) -> Result<Option<CameraSource>, sqlx::Error> {
    let (sql, args) = Query::select()
        .columns([
            "camera_url",
            "camera_kind",
            "snapshot_url",
            "camera_revision",
            "still_revision",
            "model",
            "address",
            "serial",
            "camera_source",
            "automatic_camera",
            "webcams",
            "webcam_revision",
        ])
        .expr_as(
            Expr::case(
                Expr::col("pre_print_enabled"),
                Expr::col("plate_check_revision"),
            )
            .finally(Expr::null()),
            "automatic_revision",
        )
        .expr_as(
            Func::coalesce([Expr::col("preparation_job"), Expr::col("bed_revision")]),
            "automatic_context",
        )
        .expr_as(
            Expr::case(Expr::cust("trim(access_token)").eq(""), Expr::null())
                .finally(Expr::col("access_token")),
            "secret",
        )
        .from(PRINTERS)
        .and_where(Expr::col("id").eq(id))
        .and_where(Expr::col("address").is_not_null())
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_optional(pool)
        .await
}

/// What a printer's camera is found from: the address saved for it, or for a Bambu printer, its
/// model, address, serial, and access code.
#[derive(sqlx::FromRow)]
pub(super) struct CameraSource {
    pub automatic_revision: Option<Uuid>,
    pub automatic_context: Uuid,
    #[sqlx(flatten)]
    pub external: super::camera::External,
    #[sqlx(flatten)]
    pub discovery: super::camera::Discovery,
    pub model: Option<String>,
    pub address: String,
    pub serial: Option<String>,
    pub secret: Option<String>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Removed {
    Yes,
    Missing,
}

/// Removes a printer. Its jobs stay, unlinked, keeping the printer's name; one still open ends.
pub async fn remove(mut tx: sqlx::PgTransaction<'_>, id: Uuid) -> Result<Removed, sqlx::Error> {
    // Locked first, so a session cannot open a job between ending the open ones and the delete:
    // its insert waits on this row, then fails once the printer is gone.
    let (sql, args) = Query::select()
        .expr(1)
        .from(PRINTERS)
        .and_where(Expr::col("id").eq(id))
        .and_where(Expr::col("address").is_not_null())
        .lock(LockType::Update)
        .build_sqlx(PostgresQueryBuilder);
    let current: Option<i32> = sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_optional(&mut *tx)
        .await?;
    if current.is_none() {
        return Ok(Removed::Missing);
    }
    super::materials::retire(&mut tx, id).await?;
    super::job_records::close_removed(&mut tx, id).await?;
    let (sql, args) = Query::delete()
        .from_table(PRINTERS)
        .and_where(Expr::col("id").eq(id))
        .and_where(Expr::col("address").is_not_null())
        .build_sqlx(PostgresQueryBuilder);
    let done = sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut *tx)
        .await?;
    if done.rows_affected() == 0 {
        return Ok(Removed::Missing);
    }
    tx.commit().await?;
    Ok(Removed::Yes)
}

/// Says the plate is clear after a job that ended: finished, stopped, or failed. `false` when the
/// printer is not saved, its last job has not ended, or that job's end is not `ended_at`, the end
/// the person saw (null for an end Prism3D did not see), so another job has ended since.
pub(super) async fn clear_plate(
    db: &mut sqlx::PgConnection,
    id: Uuid,
    ended_at: Option<f64>,
) -> Result<bool, sqlx::Error> {
    // The same expression `list` shows, so the end the person saw compares exactly.
    let (sql, args) = Query::update()
        .table(PRINTERS)
        .value("plate_cleared", true)
        .and_where(Expr::col("id").eq(id))
        .and_where(Expr::col("job_state").is_in(["complete", "cancelled", "error"]))
        .and_where(is_not_distinct_from(
            epoch(Expr::col("job_ended_at")),
            ended_at,
        ))
        .build_sqlx(PostgresQueryBuilder);
    let done = sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(db)
        .await?;
    Ok(done.rows_affected() > 0)
}
