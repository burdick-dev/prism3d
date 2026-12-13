//! The `printers` table. Handlers and sessions read and write printers only through here.

use sqlx::PgExecutor;
use sqlx::PgPool;
use sqlx::types::Json;
use uuid::Uuid;

mod poll;

pub(super) use poll::record;

use super::errors::Raised;
use super::protocol::Protocol;
use super::protocol::Target;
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
                serial, details, errors, camera_url,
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

pub async fn insert(
    pool: &PgPool,
    name: &str,
    location: Option<&str>,
    target: Target<'_>,
    model: &super::Model,
) -> Result<Uuid, sqlx::Error> {
    let id = Uuid::new_v4();
    sqlx::query(
        "insert into printers (id, name, protocol, address, access_token, status, model, access_user, serial, location)
         values ($1, $2, $6, $3, $4, 'connected', $5, $7, $8, $9)",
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
    .execute(pool)
    .await?;
    Ok(id)
}

/// How to reach one printer. A row whose protocol this build does not know is skipped.
#[derive(Clone)]
pub struct Connection {
    pub id: Uuid,
    pub protocol: Protocol,
    pub address: String,
    pub username: Option<String>,
    pub token: Option<String>,
    pub serial: Option<String>,
    /// Whether the model's door sensor means something, so an open door is raised as an error.
    pub door_sensor: bool,
}

impl Connection {
    pub fn target(&self) -> Target<'_> {
        Target {
            address: &self.address,
            username: self.username.as_deref(),
            secret: self.token.as_deref(),
            serial: self.serial.as_deref(),
        }
    }
}

type ConnectionRow = (
    Uuid,
    String,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
);

fn to_connection(
    (id, protocol, address, username, token, serial, model): ConnectionRow,
) -> Option<Connection> {
    let Some(protocol) = Protocol::parse(&protocol) else {
        tracing::warn!(printer = %id, %protocol, "printer uses a protocol this build does not know");
        return None;
    };
    let token = token.filter(|token| !token.trim().is_empty());
    Some(Connection {
        id,
        protocol,
        address,
        username,
        token,
        serial,
        door_sensor: super::models::resolve(model.as_deref()).door_sensor,
    })
}

pub async fn connection(pool: &PgPool, id: Uuid) -> Result<Option<Connection>, sqlx::Error> {
    let row: Option<ConnectionRow> = sqlx::query_as(
        "select id, protocol, address, access_user, access_token, serial, model from printers
         where id = $1 and address is not null",
    )
    .bind(id)
    .fetch_optional(pool)
    .await?;
    Ok(row.and_then(to_connection))
}

pub async fn connections(pool: &PgPool) -> Result<Vec<Connection>, sqlx::Error> {
    let rows: Vec<ConnectionRow> = sqlx::query_as(
        "select id, protocol, address, access_user, access_token, serial, model from printers where address is not null",
    )
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().filter_map(to_connection).collect())
}

/// What an edit saves.
pub struct Changes<'a> {
    pub name: &'a str,
    /// `None` keeps the saved location; `Some(None)` clears it.
    pub location: Option<Option<&'a str>>,
    pub model: &'a super::Model,
    pub target: Target<'a>,
    /// Reached at a new address, key, or serial: perhaps another machine.
    pub reconnect: bool,
    /// `None` keeps the saved camera; else the address to save, or `Some(None)` to forget it.
    pub camera: Option<Option<&'a str>>,
}

/// Saves a changed printer in one statement, so a save happens whole or not at all. A printer
/// that may be another machine has the fans and air duct read from the old one forgotten until
/// it reports.
pub async fn update(db: impl PgExecutor<'_>, id: Uuid, changes: Changes<'_>) -> sqlx::Result<bool> {
    let Changes {
        name,
        location,
        model,
        target,
        reconnect,
        camera,
    } = changes;
    let done = sqlx::query(
        "update printers
         set name = $2, model = $3, address = $4, access_token = $5, access_user = $6, serial = $7,
             details = CASE WHEN $8 THEN NULL ELSE details END,
             errors = CASE WHEN $8 THEN NULL ELSE errors END,
             door_opened_at = CASE WHEN $8 THEN NULL ELSE door_opened_at END,
             camera_url = CASE WHEN $9 THEN $10 ELSE camera_url END,
             location = CASE WHEN $11 THEN $12 ELSE location END
         where id = $1 and address is not null",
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
    .execute(db)
    .await?;
    Ok(done.rows_affected() > 0)
}

/// A saved printer's camera address, if it has one.
pub async fn camera(pool: &PgPool, id: Uuid) -> Result<Option<CameraSource>, sqlx::Error> {
    let source: Option<CameraSource> = sqlx::query_as(
        "select camera_url as saved, model, address, case when trim(access_token) = '' then null else access_token end as secret
         from printers where id = $1 and address is not null",
    )
    .bind(id)
    .fetch_optional(pool)
    .await?;
    Ok(source)
}

/// What a printer's camera is found from: the address saved for it, or for a Bambu printer, its
/// model, address, and access code.
#[derive(sqlx::FromRow)]
pub struct CameraSource {
    pub saved: Option<String>,
    pub model: Option<String>,
    pub address: String,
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
    pool: &PgPool,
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
    .execute(pool)
    .await?;
    Ok(done.rows_affected() > 0)
}
