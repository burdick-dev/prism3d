use serde::Serialize;
use sqlx::{PgConnection, PgPool, types::Json};
use uuid::Uuid;

use super::{Config, Time, Visit, assisted, worker};
use crate::place_climate::{MeterScope, MeterSource};
use crate::{Failure, access::Admin, places};

pub(super) async fn clock_and_meter(
    db: &mut PgConnection,
    place: Uuid,
    meter: MeterScope,
) -> sqlx::Result<(Time, Option<Uuid>)> {
    let (legacy, source) = meter.filter();
    sqlx::query_as(
        "select clock_timestamp(), (select revision from dryer_meters
         where place_id = $1 and ($2 or source_id = $3))",
    )
    .bind(place)
    .bind(legacy)
    .bind(source)
    .fetch_one(db)
    .await
}

pub(super) async fn lock_dryer(db: &mut PgConnection, code: &str) -> Result<Uuid, Failure> {
    let (place, kind): (Uuid, String) =
        sqlx::query_as("select id, kind from places where code = $1 for update")
            .bind(places::normal(code))
            .fetch_optional(db)
            .await?
            .ok_or_else(places::no_place)?;
    if kind != "dryer" {
        return Err(Failure::Refused("Choose a dryer.".into()));
    }
    Ok(place)
}

pub(super) async fn configure(
    admin: Admin,
    code: &str,
    config: Option<Config>,
    source: impl Future<Output = Result<MeterSource, Failure>>,
) -> Result<(), Failure> {
    let (mut tx, source) = admin.begin_after(source).await?;
    let meter = source.scope();
    let place = lock_dryer(&mut tx, code).await?;
    let mut detector = worker::advance(&mut tx, place, meter).await?;
    if detector.active().is_some() || assisted::active(&mut tx, place).await?.is_some() {
        return Err(Failure::Conflict(
            "Wait until this drying session ends before changing detection.".into(),
        ));
    }
    if let Some(config) = config {
        if clock_and_meter(&mut tx, place, meter).await?.1.is_none() {
            return Err(Failure::Conflict(
                "Link a power meter to this dryer first.".into(),
            ));
        }
        detector.reconfigure();
        sqlx::query(
            "insert into dryer_settings (place_id, start_watts, standby_watts, start_seconds, stop_seconds, detector)
             values ($1, $2, $3, $4, $5, $6)
             on conflict (place_id) do update set start_watts = $2, standby_watts = $3,
             start_seconds = $4, stop_seconds = $5, detector = $6, tracking = false, enabled_at = clock_timestamp()",
        )
        .bind(place)
        .bind(config.start_watts)
        .bind(config.standby_watts)
        .bind(config.start_seconds)
        .bind(config.stop_seconds)
        .bind(Json(detector))
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "insert into dryer_visits (place_id, spool_id)
             select place_id, spool_id from dryer_contents where place_id = $1
             for share on conflict do nothing",
        )
        .bind(place)
        .execute(&mut *tx)
        .await?;
    } else {
        sqlx::query("delete from dryer_settings where place_id = $1")
            .bind(place)
            .execute(&mut *tx)
            .await?;
    }
    admin.commit(tx).await
}

#[derive(Serialize)]
pub(super) struct Dryer {
    power_linked: bool,
    meter_name: Option<String>,
    config: Option<Config>,
    sessions: Vec<Session>,
}

#[derive(Serialize, sqlx::FromRow)]
struct Session {
    id: Uuid,
    revision: Uuid,
    status: String,
    reason: Option<String>,
    started_at: Time,
    ended_at: Option<Time>,
    detected_start: Option<Time>,
    detected_end: Option<Time>,
    last_reading: Option<Time>,
    watts: Option<f64>,
    corrected: bool,
    peak_watts: Option<f64>,
    energy_kwh: Option<f64>,
    target_temperature_celsius: Option<i32>,
    target_seconds: Option<i64>,
    peak_temperature_celsius: Option<f64>,
    power_interrupted: bool,
    spools: Json<Vec<Visit>>,
}

/// Resolve completed participation from inventory, not a second saved list:
/// deleting a duplicate spool can transfer its drying entries to a replacement.
async fn sessions(db: &mut PgConnection, place: Uuid) -> sqlx::Result<Vec<Session>> {
    sqlx::query_as(
        "select d.id, d.revision, d.reason, d.started_at, d.ended_at, d.detected_start, d.detected_end,
           d.last_reading, d.corrected, d.peak_watts, d.energy_kwh, d.target_temperature_celsius,
           d.target_seconds, d.power_interrupted, null::float8 as watts,
           case when active then 'active' when reason is null then 'recorded' else 'review' end as status,
           case when active then (select max(celsius) from assisted_temperatures where session_id = d.id)
               else d.peak_temperature_celsius end as peak_temperature_celsius,
           case when active then (select jsonb_agg(jsonb_build_object(
               'code', s.code, 'started_at', v.arrived_at, 'ended_at', v.left_at)
               order by v.arrived_at, s.code)
             from assisted_visits v join spools s on s.id = v.spool_id where v.session_id = d.id)
           else
           coalesce((select jsonb_agg(jsonb_build_object(
               'code', s.code, 'started_at', e.started_at,
               'ended_at', e.automatic_end)
               order by e.started_at, s.code)
             from drying_entries e join drying_entry_spools l on l.drying_entry_id = e.id
             join spools s on s.id = l.spool_id where e.automatic_session_id = d.id),
             d.suggestions) end as spools
         from dryer_sessions d where place_id = $1 order by active desc, started_at desc",
    )
    .bind(place)
    .fetch_all(db)
    .await
}

pub(super) async fn load(
    pool: &PgPool,
    code: &str,
    admin: bool,
    meter: MeterScope,
) -> Result<Dryer, Failure> {
    let mut tx = pool.begin().await?;
    sqlx::query("set transaction isolation level repeatable read, read only")
        .execute(&mut *tx)
        .await?;
    let place = places::known(&mut *tx, code).await?;
    let (legacy, source) = meter.filter();
    let meter: Option<String> = sqlx::query_scalar(
        "select device_name from dryer_meters where place_id = $1 and ($2 or source_id = $3)",
    )
    .bind(place)
    .bind(legacy)
    .bind(source)
    .fetch_optional(&mut *tx)
    .await?;
    let settings: Option<worker::Settings> =
        sqlx::query_as("select * from dryer_settings where place_id = $1")
            .bind(place)
            .fetch_optional(&mut *tx)
            .await?;
    let mut sessions = sessions(&mut tx, place).await?;
    if let Some(run) = settings.as_ref().and_then(|s| s.detector.active()) {
        if let Some(plan) = sessions
            .iter_mut()
            .find(|session| session.status == "active")
        {
            if !plan.power_interrupted {
                plan.detected_start = Some(run.started());
                plan.last_reading = Some(run.last_reading());
                plan.watts = Some(run.watts);
                plan.peak_watts = Some(run.peak_watts);
                plan.energy_kwh = run.energy();
            }
        } else {
            sessions.insert(
                0,
                Session {
                    id: run.id,
                    revision: run.id,
                    status: "active".into(),
                    reason: None,
                    started_at: run.started(),
                    ended_at: None,
                    detected_start: Some(run.started()),
                    detected_end: None,
                    last_reading: Some(run.last_reading()),
                    watts: Some(run.watts),
                    corrected: false,
                    peak_watts: Some(run.peak_watts),
                    energy_kwh: run.energy(),
                    target_temperature_celsius: None,
                    target_seconds: None,
                    peak_temperature_celsius: None,
                    power_interrupted: false,
                    spools: Json(worker::visits(&mut tx, place, run.started()).await?),
                },
            );
        }
    }
    tx.commit().await?;
    Ok(Dryer {
        power_linked: meter.is_some(),
        meter_name: meter.filter(|_| admin),
        config: settings.map(|s| s.config),
        sessions,
    })
}
