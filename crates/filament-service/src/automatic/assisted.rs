//! A person starts the clock and chooses the participants. A confirmed
//! meter interval can finish that same clock. The target never does.

use filament::spool_code::SpoolCode;
use serde::Deserialize;
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use super::detector::{Finished, Run};
use super::{Span, Time, history, store, worker};
use crate::place_climate::MeterScope;
use crate::{Failure, drying};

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
    sqlx::query_scalar("select id from dryer_sessions where place_id = $1 and active")
        .bind(place)
        .fetch_optional(db)
        .await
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
    let (id, start): (Uuid, Time) = sqlx::query_as(
        "insert into dryer_sessions (id, place_id, started_at, active,
             target_temperature_celsius, target_seconds, detected_start)
         values (coalesce($1, gen_random_uuid()), $2, coalesce($3, clock_timestamp()), true, $4, $5, $3)
         returning id, started_at",
    )
    .bind(plan.detected_id)
    .bind(place)
    .bind(observed.map(Run::started))
    .bind(plan.target_temperature_celsius)
    .bind(duration)
    .fetch_one(&mut *tx)
    .await?;
    select_visits(&mut tx, place, id, start, &spools).await?;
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
    spools: &[Uuid],
) -> Result<(), Failure> {
    let result = sqlx::query(
        "insert into assisted_visits (session_id, spool_id, arrived_at, left_at)
         select $1, s.id, greatest(v.arrived_at, $3), v.left_at
         from unnest($4::uuid[]) s(id)
         left join dryer_visits v on v.spool_id = s.id and v.place_id = $2
           and (v.left_at is null or v.left_at > $3)",
    )
    .bind(id)
    .bind(place)
    .bind(start)
    .bind(spools)
    .execute(db)
    .await;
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
    let times: Option<(Time, Time)> = sqlx::query_as(
        "select started_at, clock_timestamp() from dryer_sessions
         where place_id = $1 and id = $2 and revision = $3 and active for update",
    )
    .bind(place)
    .bind(id)
    .bind(finish.revision)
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
    let session: Option<(Uuid, Time, bool)> = sqlx::query_as(
        "select id, started_at, power_interrupted from dryer_sessions
         where place_id = $1 and active for update",
    )
    .bind(place)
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
    sqlx::query(
        "update dryer_sessions set detected_start = $2, last_reading = $3, meter_revision = $4,
            peak_watts = $5, energy_kwh = $6, power_interrupted = $7
         where id = $1 and not power_interrupted",
    )
    .bind(id)
    .bind(run.started())
    .bind(run.last_reading())
    .bind(run.meter)
    .bind(run.peak_watts)
    .bind(energy)
    .bind(interrupted)
    .execute(db)
    .await?;
    Ok(())
}

async fn complete(
    db: &mut PgConnection,
    place: Uuid,
    id: Uuid,
    end: Time,
    detected: bool,
) -> sqlx::Result<()> {
    let spans: Vec<Span> = sqlx::query_as(
        "with visits as (delete from assisted_visits where session_id = $1 returning *)
         select spool_id, arrived_at as started_at, least(left_at, $2) as ended_at
         from visits where arrived_at < least(left_at, $2)",
    )
    .bind(id)
    .bind(end)
    .fetch_all(&mut *db)
    .await?;
    sqlx::query(
        "with samples as (delete from assisted_temperatures where session_id = $1 returning *)
         update dryer_sessions set active = false, revision = gen_random_uuid(), ended_at = $2,
            detected_end = case when $3 then $2::timestamptz end,
            peak_temperature_celsius = (select max(celsius) from samples where observed_at <= $2),
            reason = case when $4 then 'unassigned' end where id = $1",
    )
    .bind(id)
    .bind(end)
    .bind(detected)
    .bind(spans.is_empty())
    .execute(&mut *db)
    .await?;
    history::replace(db, id, place, &spans).await
}
