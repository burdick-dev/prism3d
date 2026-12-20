//! The `printers` table. Handlers and sessions read and write printers only through here.

use sqlx::PgExecutor;
use sqlx::PgPool;
use sqlx::types::Json;
use uuid::Uuid;

mod connection;
mod observation;
mod poll;

pub(super) use connection::manual_for;
pub use connection::{Connection, connection, connections};
pub(super) use observation::{record_mode, reset_modes};

pub(super) use poll::record;

use super::errors::Raised;
use super::protocol::{BambuControls, DeveloperMode, Target};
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
    pub(super) connection_revision: Uuid,
    pub(super) developer_mode: Option<String>,
    pub(super) bambu_manual: bool,
    pub details: Option<Json<Details>>,
    /// The errors the printer last reported.
    pub errors: Option<Json<Vec<Raised>>>,
    /// When Prism3D saw the last job end, in Unix seconds; `None` when it did not see it end.
    pub job_ended_at: Option<f64>,
    /// Whether a person has said the plate is clear since the last job ended.
    pub plate_cleared: bool,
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
    /// The camera address can hold a password; the card gets only `camera::view`.
    pub camera_url: Option<String>,
}

/// The columns of a printer as the list shows it, before which printers to list.
macro_rules! printer_columns {
    () => {
        "select id, name, location, address, status, job_state, job_name, job_progress,
                nozzle_temp, bed_temp, model, toolheads, chamber_temp,
                print_duration, remaining_seconds, slots, light_on, access_token is not null as has_token,
                serial, connection_revision,
                CASE WHEN protocol = 'bambu' THEN developer_mode END as developer_mode,
                bambu_manual, details, errors, camera_url,
                extract(epoch from job_ended_at)::float8 as job_ended_at, plate_cleared,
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

pub(super) async fn insert(
    pool: &PgPool,
    name: &str,
    location: Option<&str>,
    target: Target<'_>,
    model: &super::Model,
    access: Option<(DeveloperMode, BambuControls)>,
) -> Result<(Uuid, Uuid), sqlx::Error> {
    let id = Uuid::new_v4();
    sqlx::query_as(
        "insert into printers (id, name, protocol, address, access_token, status, model, access_user, serial, location, developer_mode, bambu_manual)
         values ($1, $2, $6, $3, $4, 'connected', $5, $7, $8, $9, coalesce($10, 'unverified'), $11)
         returning id, connection_revision",
    )
    .bind(id)
    .bind(name.trim())
    .bind(target.address)
    .bind(target.secret)
    .bind(model.id)
    .bind(model.protocol.as_str())
    .bind(target.username)
    .bind(target.serial)
    .bind(location)
    .bind(access.map(|(mode, _)| mode.as_str()))
    .bind(access.is_some_and(|(_, controls)| controls == BambuControls::Manual))
    .fetch_one(pool)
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
    /// `None` keeps the saved camera; else the address to save, or `Some(None)` to forget it.
    pub camera: Option<Option<&'a str>>,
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
        camera,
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
             details = CASE WHEN $8 THEN NULL ELSE details END,
             errors = CASE WHEN $8 THEN NULL ELSE errors END,
             door_opened_at = CASE WHEN $8 THEN NULL ELSE door_opened_at END,
             camera_url = CASE WHEN $9 THEN $10 ELSE camera_url END,
             location = CASE WHEN $11 THEN $12 ELSE location END,
             connection_revision = coalesce($14, connection_revision),
             developer_mode = coalesce($15, developer_mode),
             bambu_manual = coalesce($16, bambu_manual and $14 is null)
         where id = $1 and connection_revision = $13 and address is not null
           and ($17::bigint is null or bambu_observation_version = $17)
           and ($8 or not coalesce($16, false) or developer_mode = 'unverified')",
    )
    .bind(id)
    .bind(name.trim())
    .bind(model.id)
    .bind(target.address)
    .bind(target.secret)
    .bind(target.username)
    .bind(target.serial)
    .bind(reconnect)
    .bind(camera.is_some())
    .bind(camera.flatten())
    .bind(location.is_some())
    .bind(location.flatten())
    .bind(revision)
    .bind(restart_as)
    .bind(developer_mode.map(DeveloperMode::as_str))
    .bind(bambu_manual)
    .bind(observed_bambu_version)
    .execute(db)
    .await?;
    Ok(done.rows_affected() > 0)
}

/// A saved printer's camera address, if it has one.
pub(super) async fn camera(pool: &PgPool, id: Uuid) -> Result<Option<CameraSource>, sqlx::Error> {
    let source: Option<CameraSource> = sqlx::query_as(
        "select camera_url as saved, model, address, serial,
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
    pub saved: Option<String>,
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
pub async fn remove(pool: &PgPool, id: Uuid) -> Result<Removed, sqlx::Error> {
    let mut tx = pool.begin().await?;
    // Locked first, so a session cannot open a job between ending the open ones and the delete:
    // its insert waits on this row, then fails once the printer is gone.
    sqlx::query("select 1 from printers where id = $1 for update")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("update jobs set ended_at = now() where printer_id = $1 and ended_at is null")
        .bind(id)
        .execute(&mut *tx)
        .await?;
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
