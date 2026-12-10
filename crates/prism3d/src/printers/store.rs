//! The `printers` table. Handlers and sessions read and write printers only through here.

use sqlx::PgExecutor;
use sqlx::PgPool;
use sqlx::types::Json;
use uuid::Uuid;

use super::errors::DOOR_OPEN;
use super::errors::Raised;
use super::protocol::Protocol;
use super::protocol::Target;
use super::status::Details;
use super::status::PrinterStatus;
use super::status::Slot;
use super::status::Toolhead;

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Printer {
    pub id: Uuid,
    pub name: String,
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
    /// When the door opened during the current job, in Unix seconds, while it is open.
    pub door_opened_at: Option<f64>,
    /// The camera's address. It may hold a password, so the card is sent only what `camera::view`
    /// shows of it.
    pub camera_url: Option<String>,
}

pub async fn list(pool: &PgPool) -> Result<Vec<Printer>, sqlx::Error> {
    sqlx::query_as(
        "select id, name, address, status, job_state, job_name, job_progress,
                nozzle_temp, bed_temp, model, toolheads, chamber_temp,
                print_duration, remaining_seconds, slots, light_on, access_token is not null as has_token, serial, details, errors,
                camera_url, extract(epoch from job_ended_at)::float8 as job_ended_at, plate_cleared,
                extract(epoch from offline_since)::float8 as offline_since,
                CASE WHEN back_at > now() - interval '1 minute'
                    THEN extract(epoch from back_at - offline_since)::float8 END as offline_for,
                CASE WHEN resumed_at > now() - interval '1 minute'
                    THEN extract(epoch from resumed_at)::float8 END as resumed_at,
                CASE WHEN resumed_at > now() - interval '1 minute'
                    THEN extract(epoch from resumed_at - paused_at)::float8 END as paused_for,
                extract(epoch from door_opened_at)::float8 as door_opened_at
         from printers
         where address is not null
         order by name",
    )
    .fetch_all(pool)
    .await
}

/// One saved printer, as the list shows it.
pub async fn printer(pool: &PgPool, id: Uuid) -> Result<Option<Printer>, sqlx::Error> {
    sqlx::query_as(
        "select id, name, address, status, job_state, job_name, job_progress,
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
                extract(epoch from door_opened_at)::float8 as door_opened_at
         from printers
         where id = $1 and address is not null",
    )
    .bind(id)
    .fetch_optional(pool)
    .await
}

pub async fn insert(
    pool: &PgPool,
    name: &str,
    target: Target<'_>,
    model: &super::Model,
) -> Result<Uuid, sqlx::Error> {
    let id = Uuid::new_v4();
    sqlx::query(
        "insert into printers (id, name, protocol, address, access_token, status, model, access_user, serial)
         values ($1, $2, $6, $3, $4, 'connected', $5, $7, $8)",
    )
    .bind(id)
    .bind(name.trim())
    .bind(target.address)
    .bind(target.secret)
    .bind(model.id)
    .bind(model.protocol.as_str())
    .bind(target.username)
    .bind(target.serial)
    .execute(pool)
    .await?;
    Ok(id)
}

/// How to reach one printer. A row whose protocol this build does not know is skipped.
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
             camera_url = CASE WHEN $9 THEN $10 ELSE camera_url END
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

/// Saves one poll. `false` means no printer row matched: the printer was removed, or edited to
/// a new address, key, or serial, so this poll is from a machine it no longer points at.
/// When `readings` is `None` the heaters were not read, and the stored readings stay.
pub(super) async fn record(
    pool: &PgPool,
    printer: &Connection,
    update: &PrinterStatus,
) -> Result<bool, sqlx::Error> {
    // A printer that does not answer says nothing new: its last job and readings stay, timed by
    // when it was last seen. A pause, resume or end first seen after it answers again happened
    // at a time Prism3D did not see, so it is not given one.
    let answered = update.state != "unavailable";
    let readings = update.readings.as_ref().filter(|_| answered);
    let done = sqlx::query(
        "update printers
         set status = $2,
             job_state = CASE WHEN $19 THEN $3 ELSE job_state END,
             job_name = CASE WHEN $19 THEN $4 ELSE job_name END,
             job_progress = CASE WHEN $19 THEN $5 ELSE job_progress END,
             print_duration = CASE WHEN $19 THEN $9 ELSE print_duration END,
             remaining_seconds = CASE WHEN $19 THEN $14 ELSE remaining_seconds END,
             job_ended_at = CASE
                 WHEN $3 IN ('complete', 'cancelled', 'error')
                     AND job_state IN ('printing', 'paused') AND status IS DISTINCT FROM 'unavailable'
                     THEN now()
                 WHEN $3 IN ('printing', 'paused') THEN NULL
                 ELSE job_ended_at END,
             plate_cleared = CASE WHEN $3 IN ('printing', 'paused') THEN false ELSE plate_cleared END,
             seen_at = CASE WHEN $19 THEN now() ELSE seen_at END,
             offline_since = CASE
                 WHEN NOT $19 AND status IS DISTINCT FROM 'unavailable' THEN coalesce(seen_at, now())
                 ELSE offline_since END,
             back_at = CASE
                 WHEN $19 AND status = 'unavailable' AND offline_since IS NOT NULL THEN now()
                 ELSE back_at END,
             paused_at = CASE
                 WHEN $3 = 'paused' AND job_state IS DISTINCT FROM 'paused' THEN
                     CASE WHEN status IS DISTINCT FROM 'unavailable' THEN now() END
                 ELSE paused_at END,
             resumed_at = CASE
                 WHEN $3 = 'printing' AND job_state = 'paused' THEN
                     CASE WHEN status IS DISTINCT FROM 'unavailable' THEN now() END
                 ELSE resumed_at END,
             nozzle_temp = CASE WHEN $6 THEN $7 ELSE nozzle_temp END,
             bed_temp = CASE WHEN $6 THEN $8 ELSE bed_temp END,
             chamber_temp = CASE WHEN $6 THEN $10 ELSE chamber_temp END,
             toolheads = CASE WHEN $6 THEN $11 ELSE toolheads END,
             slots = CASE WHEN $6 THEN $12 ELSE slots END,
             light_on = CASE WHEN $6 THEN $13 ELSE light_on END,
             details = CASE WHEN $6 THEN $15 ELSE details END,
             errors = CASE WHEN $19 THEN $20 ELSE errors END,
             door_opened_at = CASE WHEN NOT $19 THEN door_opened_at WHEN $21 THEN coalesce(door_opened_at, now()) END
         where id = $1 and address = $16 and access_token is not distinct from $17
           and serial is not distinct from $18",
    )
    .bind(printer.id)
    .bind(&update.state)
    .bind(&update.job_state)
    .bind(&update.job_name)
    .bind(update.job_progress)
    .bind(readings.is_some())
    .bind(readings.and_then(|readings| readings.nozzle))
    .bind(readings.and_then(|readings| readings.bed))
    .bind(update.print_duration)
    .bind(readings.and_then(|readings| readings.chamber))
    .bind(readings.map(|readings| Json(readings.toolheads.clone())))
    .bind(readings.and_then(|readings| readings.slots.clone().map(Json)))
    .bind(readings.and_then(|readings| readings.light))
    .bind(update.remaining_seconds)
    .bind(readings.map(|readings| Json(readings.details.clone())))
    .bind(&printer.address)
    .bind(&printer.token)
    .bind(&printer.serial)
    .bind(answered)
    .bind(Json(&update.errors))
    .bind(update.errors.iter().any(|error| error.message == DOOR_OPEN))
    .execute(pool)
    .await?;
    Ok(done.rows_affected() > 0)
}
