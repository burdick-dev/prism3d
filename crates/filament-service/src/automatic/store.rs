use serde::Serialize;
use sqlx::{PgConnection, PgPool, types::Json};
use uuid::Uuid;

use super::{Config, Time, Visit, worker};
use crate::{Failure, access::Admin, places};

pub(super) async fn clock_and_meter(
    db: &mut PgConnection,
    place: Uuid,
) -> sqlx::Result<(Time, Option<Uuid>)> {
    sqlx::query_as(
        "select clock_timestamp(), (select b.revision from place_climate_bindings b
         join home_assistant_source h on h.source_id = b.source_id and h.url = b.source
         where b.place_id = $1 and b.power is not null)",
    )
    .bind(place)
    .fetch_one(db)
    .await
}

pub(super) async fn configure(
    admin: Admin,
    code: &str,
    config: Option<Config>,
) -> Result<(), Failure> {
    let mut tx = admin.begin().await?;
    let (place, kind): (Uuid, String) =
        sqlx::query_as("select id, kind from places where code = $1 for update")
            .bind(places::normal(code))
            .fetch_optional(&mut *tx)
            .await?
            .ok_or_else(places::no_place)?;
    if kind != "dryer" {
        return Err(Failure::Refused("Choose a dryer.".into()));
    }
    let mut detector = worker::advance(&mut tx, place).await?;
    if detector.active().is_some() {
        return Err(Failure::Conflict(
            "Wait until this drying session ends before changing detection.".into(),
        ));
    }
    if let Some(config) = config {
        if clock_and_meter(&mut tx, place).await?.1.is_none() {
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
             select place_id, id from spools where place_id = $1 and archived_at is null and not on_order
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
    detected_start: Time,
    detected_end: Option<Time>,
    last_reading: Time,
    watts: Option<f64>,
    corrected: bool,
    peak_watts: f64,
    energy_kwh: Option<f64>,
    spools: Json<Vec<Visit>>,
}

/// Resolve completed participation from inventory, not a second saved list:
/// deleting a duplicate spool can transfer its drying entries to a replacement.
async fn sessions(db: &mut PgConnection, place: Uuid) -> sqlx::Result<Vec<Session>> {
    sqlx::query_as(
        "select d.*, null::float8 as watts, case when reason is null then 'recorded' else 'review' end as status,
           coalesce((select jsonb_agg(jsonb_build_object(
               'code', s.code, 'started_at', e.started_at,
               'ended_at', e.automatic_end)
               order by e.started_at, s.code)
             from drying_entries e join drying_entry_spools l on l.drying_entry_id = e.id
             join spools s on s.id = l.spool_id where e.automatic_session_id = d.id),
             d.suggestions) as spools
         from dryer_sessions d where place_id = $1 order by started_at desc",
    )
    .bind(place)
    .fetch_all(db)
    .await
}

pub(super) async fn load(pool: &PgPool, code: &str, admin: bool) -> Result<Dryer, Failure> {
    let mut tx = pool.begin().await?;
    sqlx::query("set transaction isolation level repeatable read, read only")
        .execute(&mut *tx)
        .await?;
    let place = places::known(&mut *tx, code).await?;
    let (_, meter) = clock_and_meter(&mut tx, place).await?;
    let meter_name = sqlx::query_scalar(
        "select device_name from place_climate_bindings where place_id = $1 and revision = $2 and $3",
    )
    .bind(place)
    .bind(meter)
    .bind(admin)
    .fetch_optional(&mut *tx)
    .await?;
    let settings: Option<worker::Settings> =
        sqlx::query_as("select * from dryer_settings where place_id = $1")
            .bind(place)
            .fetch_optional(&mut *tx)
            .await?;
    let mut sessions = sessions(&mut tx, place).await?;
    if let Some(run) = settings.as_ref().and_then(|s| s.detector.active()) {
        sessions.insert(
            0,
            Session {
                id: run.id,
                revision: run.id,
                status: "active".into(),
                reason: None,
                started_at: run.started(),
                ended_at: None,
                detected_start: run.started(),
                detected_end: None,
                last_reading: run.last_reading(),
                watts: Some(run.watts),
                corrected: false,
                peak_watts: run.peak_watts,
                energy_kwh: run.energy(),
                spools: Json(worker::visits(&mut tx, place, run.started()).await?),
            },
        );
    }
    tx.commit().await?;
    Ok(Dryer {
        power_linked: meter.is_some(),
        meter_name,
        config: settings.map(|s| s.config),
        sessions,
    })
}
