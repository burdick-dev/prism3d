//! The `printers` table. Handlers and sessions read and write printers only through here.

use sqlx::PgExecutor;
use sqlx::PgPool;
use sqlx::types::Json;
use uuid::Uuid;

mod connection;
mod creation;
mod observation;
mod poll;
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
pub(super) use webcams::{record_webcams, reset_webcams, save_camera, still_current};

use super::errors::Raised;
use super::protocol::{DeveloperMode, Target};
use super::status::Details;
use super::status::Slot;
use super::status::Toolhead;

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Printer {
    pub id: Uuid,
    pub name: String,
    pub location: Option<String>,
    pub address: String,
    pub status: Option<String>,
    pub job_state: Option<String>,
    pub job_name: Option<String>,
    pub job_progress: Option<f64>,
    pub nozzle_temp: Option<f64>,
    pub bed_temp: Option<f64>,
    pub model: Option<String>,
    pub toolheads: Option<Json<Vec<Toolhead>>>,
    pub chamber_temp: Option<f64>,
    pub print_duration: Option<f64>,
    pub remaining_seconds: Option<f64>,
    pub slots: Option<Json<Vec<Slot>>>,
    pub light_on: Option<bool>,
    pub has_token: bool,
    pub serial: Option<String>,
    pub(super) connection_revision: Option<Uuid>,
    /// Admin preview precondition, including the discovery report it displayed.
    pub(super) overlay_revision: Vec<Uuid>,
    pub(super) developer_mode: Option<String>,
    pub(super) bambu_manual: bool,
    pub details: Option<Json<Details>>,
    /// The errors the printer last reported.
    pub errors: Option<Json<Vec<Raised>>>,
    /// When Prism3D saw the last job end, in Unix seconds; `None` when it did not see it end.
    pub job_ended_at: Option<f64>,
    /// Whether a person has said the plate is clear since the last job ended.
    pub plate_cleared: bool,
    pub(super) preparation_result: Option<String>,
    /// When Prism3D last heard from the printer before it stopped answering, in Unix seconds.
    pub offline_since: Option<f64>,
    /// How long the printer was gone, in seconds, for a minute after it answers again.
    pub offline_for: Option<f64>,
    /// When the job resumed, in Unix seconds, for a minute after it does.
    pub resumed_at: Option<f64>,
    /// How long the job was paused, in seconds, for a minute after it resumes.
    pub paused_for: Option<f64>,
    /// When the job paused, in Unix seconds, while it is paused and Prism3D saw it pause.
    pub paused_at: Option<f64>,
    /// When Prism3D first saw the current job, in Unix seconds, while there is one.
    pub job_started_at: Option<f64>,
    /// When the door opened during the current job, in Unix seconds, while it is open.
    pub door_opened_at: Option<f64>,
    pub(super) camera_rotation: Option<i16>,
    #[sqlx(flatten)]
    pub(super) external: super::camera::External,
    #[sqlx(flatten)]
    pub(super) discovery: super::camera::Discovery,
}

/// The columns of a printer as the list shows it, before which printers to list.
macro_rules! printer_columns {
    () => {
        "select id, name, location, address, status, job_state, job_name, job_progress,
                nozzle_temp, bed_temp, model, toolheads, chamber_temp,
                print_duration, remaining_seconds, slots, light_on, access_token is not null as has_token,
                serial, CASE WHEN protocol = 'bambu' OR (protocol = 'prusalink' AND prusa_hardware IS NOT NULL)
                    THEN connection_revision END AS connection_revision,
                array[connection_revision, camera_revision, still_revision, webcam_revision] as overlay_revision,
                CASE WHEN protocol = 'bambu' THEN developer_mode END as developer_mode,
                bambu_manual, details, errors, camera_url, camera_kind, snapshot_url, camera_revision, still_revision,
                camera_source, automatic_camera, webcams, webcam_revision, camera_rotation,
                extract(epoch from job_ended_at)::float8 as job_ended_at, plate_cleared, preparation_result,
                extract(epoch from offline_since)::float8 as offline_since,
                CASE WHEN back_at > now() - interval '1 minute'
                    THEN extract(epoch from back_at - offline_since)::float8 END as offline_for,
                CASE WHEN resumed_at > now() - interval '1 minute'
                    THEN extract(epoch from resumed_at)::float8 END as resumed_at,
                CASE WHEN resumed_at > now() - interval '1 minute'
                    THEN extract(epoch from resumed_at - paused_at)::float8 END as paused_for,
                CASE WHEN job_state = 'paused' THEN extract(epoch from paused_at)::float8 END as paused_at,
                (select extract(epoch from started_at)::float8 from jobs
                 where jobs.printer_id = printers.id and ended_at is null and jobs.name is not distinct from printers.job_name) as job_started_at,
                extract(epoch from door_opened_at)::float8 as door_opened_at
         from printers"
    };
}

pub async fn list(pool: &PgPool) -> Result<Vec<Printer>, sqlx::Error> {
    sqlx::query_as(concat!(
        printer_columns!(),
        " where address is not null order by name"
    ))
    .fetch_all(pool)
    .await
}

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
    sqlx::query_scalar(
        "update printers set door_opened_at = case when door_opened_at is not null then now() end,
            preparation_job=null, preparation_result=null
         where id=$1 returning case when pre_print_enabled and protocol='bambu' then plate_check_revision end",
    ).bind(printer).fetch_one(db).await
}

/// A production reservation cannot displace observed work. This snapshot
/// is not a live preflight and never authorizes a physical start.
pub async fn lock_idle(db: &mut sqlx::PgConnection, id: Uuid) -> sqlx::Result<Option<Binding>> {
    let idle = sqlx::query_as::<_, Binding>(
        "select connection_revision as revision,model,bed_revision from printers where id=$1 and address is not null
         and status='connected' and job_state='standby' for share",
    )
    .bind(id)
    .fetch_optional(&mut *db)
    .await?;
    if idle.is_none() {
        return Ok(None);
    }
    let available: bool = sqlx::query_scalar(
        "select not exists(select from jobs where printer_id=$1 and ended_at is null)",
    )
    .bind(id)
    .fetch_one(db)
    .await?;
    Ok(idle.filter(|_| available))
}

/// One saved printer, as the list shows it.
pub async fn printer(pool: &PgPool, id: Uuid) -> Result<Option<Printer>, sqlx::Error> {
    sqlx::query_as(concat!(
        printer_columns!(),
        " where id = $1 and address is not null"
    ))
    .bind(id)
    .fetch_optional(pool)
    .await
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
    let Changes {
        name,
        location,
        model,
        target,
        reconnect,
        camera: _,
        camera_rotation,
        revision,
        restart_as,
        observed_bambu_version,
        developer_mode,
        bambu_manual,
    } = changes;
    let done = sqlx::query(
        "update printers
         set name = $2, model = $3, address = $4, access_token = $5, access_user = $6, serial = $7,
             prusa_hardware = CASE WHEN $8 THEN NULL ELSE prusa_hardware END,
             snapmaker_hardware = CASE WHEN $14::uuid IS NOT NULL THEN NULL ELSE snapmaker_hardware END,
             details = CASE WHEN $8 THEN NULL WHEN model IS DISTINCT FROM $3
                       THEN details - 'configured_mode' - 'firmware_version' ELSE details END,
             errors = CASE WHEN $8 THEN NULL ELSE errors END,
             door_opened_at = CASE WHEN $8 THEN NULL ELSE door_opened_at END,
             webcams = CASE WHEN $14::uuid IS NOT NULL THEN NULL ELSE webcams END,
             automatic_camera = CASE WHEN $8 THEN NULL ELSE automatic_camera END,
             location = CASE WHEN $9 THEN $10 ELSE location END,
             camera_rotation = CASE WHEN $16 THEN $17 ELSE camera_rotation END,
             connection_revision = coalesce($14, connection_revision),
             developer_mode = coalesce($12, developer_mode),
             bambu_manual = coalesce($13, bambu_manual and $14 is null)
         where id = $1 and connection_revision = $11 and address is not null
           and ($15::bigint is null or bambu_observation_version = $15)
           and ($8 or not coalesce($13, false) or developer_mode = 'unverified')",
    )
    .bind(id)
    .bind(name.trim())
    .bind(model.id)
    .bind(target.address)
    .bind(target.secret)
    .bind(target.username)
    .bind(target.serial)
    .bind(reconnect)
    .bind(location.is_some())
    .bind(location.flatten())
    .bind(revision)
    .bind(developer_mode.map(DeveloperMode::as_str))
    .bind(bambu_manual)
    .bind(restart_as)
    .bind(observed_bambu_version)
    .bind(camera_rotation.is_some())
    .bind(camera_rotation.flatten())
    .execute(db)
    .await?;
    Ok(done.rows_affected() > 0)
}

/// A saved printer's camera address, if it has one.
pub(super) async fn camera(pool: &PgPool, id: Uuid) -> Result<Option<CameraSource>, sqlx::Error> {
    let source: Option<CameraSource> = sqlx::query_as(
        "select camera_url, camera_kind, snapshot_url, camera_revision, still_revision, model, address, serial,
                case when pre_print_enabled then plate_check_revision end as automatic_revision,
                coalesce(preparation_job,bed_revision) as automatic_context,
                camera_source, automatic_camera, webcams, webcam_revision,
                case when trim(access_token) = '' then null else access_token end as secret
         from printers where id = $1 and address is not null",
    )
    .bind(id)
    .fetch_optional(pool)
    .await?;
    Ok(source)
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
    let current: Option<i32> = sqlx::query_scalar(
        "select 1 from printers where id = $1 and address is not null for update",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?;
    if current.is_none() {
        return Ok(Removed::Missing);
    }
    super::materials::retire(&mut tx, id).await?;
    super::job_records::close_removed(&mut tx, id).await?;
    let done = sqlx::query("delete from printers where id = $1 and address is not null")
        .bind(id)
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
    let done = sqlx::query(
        "update printers set plate_cleared = true
         where id = $1 and job_state in ('complete', 'cancelled', 'error')
           and extract(epoch from job_ended_at)::float8 is not distinct from $2",
    )
    .bind(id)
    .bind(ended_at)
    .execute(db)
    .await?;
    Ok(done.rows_affected() > 0)
}
