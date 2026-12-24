mod sessions;

use sea_query::{
    Expr, ExprTrait, Func, LockType, OnConflict, PostgresQueryBuilder, Query, SelectStatement,
};
use sea_query_sqlx::SqlxBinder;
use serde::Serialize;
use sqlx::{AssertSqlSafe, PgConnection, PgPool, types::Json};
use uuid::Uuid;

use super::{Config, Time, Visit, assisted, worker};
use crate::place_climate::{MeterScope, Sources};
use crate::{Failure, access::Admin, places};

pub(super) async fn clock_and_meter(
    db: &mut PgConnection,
    place: Uuid,
    meter: MeterScope,
) -> sqlx::Result<(Time, Option<Uuid>)> {
    let (sql, args) = Query::select()
        .expr(Func::cust("clock_timestamp"))
        .expr(meter_at(place, meter).column("revision").take())
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_one(db)
        .await
}

fn meter_at(place: Uuid, meter: MeterScope) -> SelectStatement {
    Query::select()
        .from("dryer_meters")
        .and_where(Expr::col("place_id").eq(place))
        .and_where(Expr::col("source_id").eq(meter.map(Uuid::from)))
        .take()
}

pub(super) async fn lock_dryer(db: &mut PgConnection, code: &str) -> Result<Uuid, Failure> {
    let (sql, args) = Query::select()
        .columns(["id", "kind"])
        .from("places")
        .and_where(Expr::col("code").eq(places::normal(code)))
        .lock(LockType::Update)
        .build_sqlx(PostgresQueryBuilder);
    let (place, kind): (Uuid, String) = sqlx::query_as_with(AssertSqlSafe(sql), args)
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
    sources: &Sources,
) -> Result<(), Failure> {
    let (mut tx, source) = admin
        .begin_after(async { Ok(sources.meter_source().await?) })
        .await?;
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
        save_config(&mut tx, place, config, detector).await?;
        seed_visits(&mut tx, place).await?;
    } else {
        let (sql, args) = Query::delete()
            .from_table("dryer_settings")
            .and_where(Expr::col("place_id").eq(place))
            .build_sqlx(PostgresQueryBuilder);
        sqlx::query_with(AssertSqlSafe(sql), args)
            .execute(&mut *tx)
            .await?;
    }
    admin.commit(tx).await
}

pub(super) fn encode_json(value: impl Serialize) -> sqlx::Result<serde_json::Value> {
    serde_json::to_value(value).map_err(|error| sqlx::Error::Encode(Box::new(error)))
}

async fn save_config(
    db: &mut PgConnection,
    place: Uuid,
    config: Config,
    detector: super::detector::Detector,
) -> sqlx::Result<()> {
    const CONFIG: [&str; 5] = [
        "start_watts",
        "standby_watts",
        "start_seconds",
        "stop_seconds",
        "detector",
    ];
    let (sql, args) = Query::insert()
        .into_table("dryer_settings")
        .columns(["place_id"].into_iter().chain(CONFIG))
        .values_panic([
            place.into(),
            config.start_watts.into(),
            config.standby_watts.into(),
            config.start_seconds.into(),
            config.stop_seconds.into(),
            encode_json(detector)?.into(),
        ])
        .on_conflict(
            OnConflict::column("place_id")
                .update_columns(CONFIG)
                .value("tracking", false)
                .value("enabled_at", Func::cust("clock_timestamp"))
                .to_owned(),
        )
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(db)
        .await?;
    Ok(())
}

async fn seed_visits(db: &mut PgConnection, place: Uuid) -> sqlx::Result<()> {
    let contents = Query::select()
        .columns(["place_id", "spool_id"])
        .from("dryer_contents")
        .and_where(Expr::col("place_id").eq(place))
        .lock(LockType::Share)
        .take();
    let (sql, args) = Query::insert()
        .into_table("dryer_visits")
        .columns(["place_id", "spool_id"])
        .select_from(contents)
        .expect("the contents selections match the visit columns")
        .on_conflict(OnConflict::new().do_nothing().to_owned())
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(db)
        .await?;
    Ok(())
}

pub(super) async fn settings(
    db: &mut PgConnection,
    place: Uuid,
    lock: Option<LockType>,
) -> sqlx::Result<Option<worker::Settings>> {
    let mut query = Query::select();
    query
        .columns([
            "start_watts",
            "standby_watts",
            "start_seconds",
            "stop_seconds",
            "detector",
        ])
        .from("dryer_settings")
        .and_where(Expr::col("place_id").eq(place));
    if let Some(lock) = lock {
        query.lock(lock);
    }
    let (sql, args) = query.build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_optional(db)
        .await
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

async fn snapshot(db: &mut PgConnection) -> sqlx::Result<()> {
    // Keep the settings, meter and sessions on one PostgreSQL snapshot.
    // ast-grep-ignore: owner-handwritten-query
    sqlx::query("set transaction isolation level repeatable read, read only")
        .execute(db)
        .await?;
    Ok(())
}

pub(super) async fn load(
    pool: &PgPool,
    code: &str,
    admin: bool,
    meter: MeterScope,
) -> Result<Dryer, Failure> {
    let mut tx = pool.begin().await?;
    snapshot(&mut tx).await?;
    let place = places::known(&mut *tx, code).await?;
    let (sql, args) = meter_at(place, meter)
        .column("device_name")
        .build_sqlx(PostgresQueryBuilder);
    let meter: Option<String> = sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_optional(&mut *tx)
        .await?;
    let settings = settings(&mut tx, place, None).await?;
    let mut sessions = sessions::list(&mut tx, place).await?;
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
