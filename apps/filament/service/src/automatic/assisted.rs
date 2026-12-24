//! A person starts the clock and chooses the participants. A confirmed
//! meter interval can finish that same clock. The target never does.

mod completion;

use filament::spool_code::SpoolCode;
use sea_query::{
    Expr, ExprTrait, Func, JoinType, LockType, PostgresQueryBuilder, Query, SelectStatement,
};
use sea_query_sqlx::SqlxBinder;
use serde::Deserialize;
use sqlx::{AssertSqlSafe, PgConnection, PgPool};
use uuid::Uuid;

use super::detector::{Finished, Run};
use super::{Time, store, worker};
use crate::place_climate::MeterScope;
use crate::{Failure, drying};
use completion::complete;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Plan {
    spools: Vec<SpoolCode>,
    target_temperature_celsius: i32,
    target_hours: f64,
    /// Required when adding targets to a session already visible on the dryer.
    detected_id: Option<Uuid>,
}

impl Plan {
    fn codes(&self) -> Result<Vec<&str>, Failure> {
        let mut codes: Vec<_> = self.spools.iter().map(SpoolCode::as_str).collect();
        codes.sort_unstable();
        codes.dedup();
        if codes.is_empty() || codes.len() != self.spools.len() {
            return Err(Failure::Refused(
                "Choose one or more spools, each only once.".into(),
            ));
        }
        Ok(codes)
    }
}

fn changed() -> Failure {
    Failure::Conflict("This dryer's session changed. Reopen the dryer to check it.".into())
}

pub(super) async fn active(db: &mut PgConnection, place: Uuid) -> sqlx::Result<Option<Uuid>> {
    let (sql, args) = active_session(place)
        .column("id")
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_optional(db)
        .await
}

fn active_session(place: Uuid) -> SelectStatement {
    Query::select()
        .from("dryer_sessions")
        .and_where(Expr::col("place_id").eq(place))
        .and_where(Expr::col("active"))
        .take()
}

pub(super) async fn start(
    pool: &PgPool,
    code: &str,
    plan: Plan,
    meter: MeterScope,
) -> Result<Uuid, Failure> {
    let duration = drying::duration_seconds(plan.target_temperature_celsius, plan.target_hours)?;
    let codes = plan.codes()?;
    let mut tx = pool.begin().await?;
    let place = store::lock_dryer(&mut tx, code).await?;
    let detector = worker::advance(&mut tx, place, meter).await?;
    let observed = detector.active();
    if active(&mut tx, place).await?.is_some() || observed.map(|r| r.id) != plan.detected_id {
        return Err(changed());
    }
    let spools = drying::in_use(&mut tx, &codes).await?;
    let detected_start = observed.map(Run::started);
    let (sql, args) = Query::insert()
        .into_table("dryer_sessions")
        .columns([
            "id",
            "place_id",
            "started_at",
            "active",
            "target_temperature_celsius",
            "target_seconds",
            "detected_start",
        ])
        .values_panic([
            Func::coalesce([
                Expr::val(plan.detected_id),
                Func::cust("gen_random_uuid").into(),
            ])
            .into(),
            place.into(),
            Func::coalesce([
                Expr::val(detected_start),
                Func::cust("clock_timestamp").into(),
            ])
            .into(),
            true.into(),
            plan.target_temperature_celsius.into(),
            duration.into(),
            detected_start.into(),
        ])
        .returning(Query::returning().columns(["id", "started_at"]))
        .build_sqlx(PostgresQueryBuilder);
    let (id, start): (Uuid, Time) = sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_one(&mut *tx)
        .await?;
    select_visits(&mut tx, place, id, start, spools).await?;
    tx.commit().await?;
    Ok(id)
}

/// Preserve actual participation if the meter saw a run before its plan
/// was entered. Explicitly selected rolls with no location record begin
/// at the start. Recording a plan never moves stock.
async fn select_visits(
    db: &mut PgConnection,
    place: Uuid,
    id: Uuid,
    start: Time,
    spools: Vec<Uuid>,
) -> Result<(), Failure> {
    let selected = Query::select()
        .expr_as(
            Func::cust("unnest").arg(Expr::val(spools).cast_as("uuid[]")),
            "spool_id",
        )
        .take();
    let participation = Query::select()
        .expr(Expr::val(id))
        .column(("s", "spool_id"))
        .expr(Func::greatest([
            Expr::col(("v", "arrived_at")),
            Expr::val(start),
        ]))
        .column(("v", "left_at"))
        .from_subquery(selected, "s")
        .join_as(
            JoinType::LeftJoin,
            "dryer_visits",
            "v",
            Expr::col(("v", "spool_id"))
                .equals(("s", "spool_id"))
                .and(Expr::col(("v", "place_id")).eq(place))
                .and(
                    Expr::col(("v", "left_at"))
                        .is_null()
                        .or(Expr::col(("v", "left_at")).gt(start)),
                ),
        )
        .take();
    let (sql, args) = Query::insert()
        .into_table("assisted_visits")
        .columns(["session_id", "spool_id", "arrived_at", "left_at"])
        .select_from(participation)
        .expect("the participation selections match the assisted visit columns")
        .build_sqlx(PostgresQueryBuilder);
    let result = sqlx::query_with(AssertSqlSafe(sql), args).execute(db).await;
    if let Err(error) = result {
        if error
            .as_database_error()
            .is_some_and(|e| e.is_unique_violation())
        {
            return Err(Failure::Conflict(
                "A selected spool is already drying in another session.".into(),
            ));
        }
        return Err(error.into());
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Finish {
    revision: Uuid,
    finished_at: Option<Time>,
}

pub(super) async fn finish(
    pool: &PgPool,
    code: &str,
    id: Uuid,
    finish: Finish,
    meter: MeterScope,
) -> Result<(), Failure> {
    let mut tx = pool.begin().await?;
    let place = store::lock_dryer(&mut tx, code).await?;
    // Drain pending edges first. If standby already finished the run, the
    // worker owns its boundary; don't overwrite it with the button time.
    let mut detector = worker::advance(&mut tx, place, meter).await?;
    let (sql, args) = active_session(place)
        .column("started_at")
        .expr(Func::cust("clock_timestamp"))
        .and_where(Expr::col("id").eq(id))
        .and_where(Expr::col("revision").eq(finish.revision))
        .lock(LockType::Update)
        .build_sqlx(PostgresQueryBuilder);
    let times: Option<(Time, Time)> = sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_optional(&mut *tx)
        .await?;
    let Some((start, now)) = times else {
        tx.commit().await?;
        return Err(changed());
    };
    let end = finish.finished_at.unwrap_or(now);
    if end.timestamp_micros() <= start.timestamp_micros() || end > now {
        return Err(Failure::Refused(
            "Choose a finish after the start and not in the future.".into(),
        ));
    }
    if let Some(run) = detector.active() {
        measurements(&mut tx, id, run, run.energy(), false).await?;
    }
    complete(&mut tx, place, id, end, false).await?;
    detector.manual_finish();
    worker::save(&mut tx, place, &detector).await?;
    tx.commit().await?;
    Ok(())
}

/// A power outage cannot supply an end. Keep the person's timer going
/// until they finish it, without recording a second automatic run.
pub(super) async fn reconcile(
    db: &mut PgConnection,
    place: Uuid,
    finished: &Finished,
) -> sqlx::Result<bool> {
    let (sql, args) = active_session(place)
        .columns(["id", "started_at", "power_interrupted"])
        .lock(LockType::Update)
        .build_sqlx(PostgresQueryBuilder);
    let session: Option<(Uuid, Time, bool)> = sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_optional(&mut *db)
        .await?;
    let Some((id, start, interrupted)) = session else {
        return Ok(false);
    };
    if !interrupted {
        let end = finished.ended_at.filter(|at| *at > start);
        measurements(db, id, &finished.run, finished.energy_kwh, end.is_none()).await?;
        if let Some(end) = end {
            complete(db, place, id, end, true).await?;
        }
    }
    Ok(true)
}

async fn measurements(
    db: &mut PgConnection,
    id: Uuid,
    run: &Run,
    energy: Option<f64>,
    interrupted: bool,
) -> sqlx::Result<()> {
    let (sql, args) = Query::update()
        .table("dryer_sessions")
        .value("detected_start", run.started())
        .value("last_reading", run.last_reading())
        .value("meter_revision", run.meter)
        .value("peak_watts", run.peak_watts)
        .value("energy_kwh", energy)
        .value("power_interrupted", interrupted)
        .and_where(Expr::col("id").eq(id))
        .and_where(Expr::col("power_interrupted").not())
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(db)
        .await?;
    Ok(())
}
