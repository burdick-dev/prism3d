use chrono::{TimeDelta, Utc};
use sqlx::PgPool;
use uuid::Uuid;

use super::detector::{Detector, Sample};
use super::{Config, Time, worker};
use crate::database::Pool;

mod sqlite;

const CONFIG: Config = Config {
    start_watts: 20.0,
    standby_watts: 2.0,
    start_seconds: 10,
    stop_seconds: 40,
};

fn reading(second: i64, watts: Option<f64>) -> Sample {
    Sample {
        at: Time::from_timestamp(second, 0).unwrap(),
        meter: Uuid::nil(),
        watts,
        energy_meter: Some(Uuid::nil()),
        kwh: Some(second as f64 / 1000.0),
    }
}

fn feed(detector: &mut Detector, values: &[(i64, f64)]) {
    for &(at, watts) in values {
        assert!(
            detector
                .observe(&CONFIG, &reading(at, Some(watts)))
                .is_none()
        );
    }
}

#[test]
fn spike_then_cycles_count_elapsed_time_between_first_confirmed_edges() {
    let mut d = Detector::default();
    feed(&mut d, &[(0, 700.), (9, 19.), (20, 20.), (29, 30.)]);
    assert!(d.active().is_none());
    feed(
        &mut d,
        &[
            (30, 42.),
            (31, 1.),
            (69, 3.),
            (70, 90.),
            (80, 2.),
            (119, 0.),
        ],
    );
    let id = d.active().unwrap().id;
    let end = d.observe(&CONFIG, &reading(120, Some(0.))).unwrap();
    assert_eq!(id, end.run.id);
    assert_eq!(end.run.started().timestamp(), 20);
    assert_eq!(end.ended_at.unwrap().timestamp(), 80);
    assert_eq!(end.run.peak_watts, 90.);
    assert_eq!(end.energy_kwh, Some(0.06));
    assert!(d.active().is_none());
    feed(&mut d, &[(120, 30.), (30, 42.), (121, 0.)]);
}

#[test]
fn interruptions_do_not_invent_a_finish_or_count_the_same_run_again() {
    for outage in [
        reading(20, None),
        reading(101, Some(50.)),
        Sample {
            meter: Uuid::new_v4(),
            ..reading(20, Some(50.))
        },
    ] {
        let mut d = Detector::default();
        feed(&mut d, &[(0, 32.), (10, 31.), (11, 0.)]);
        let run = d.observe(&CONFIG, &outage).unwrap();
        assert!(run.ended_at.is_none());
        assert!(run.energy_kwh.is_none());
        feed(
            &mut d,
            &[(105, 35.), (115, 35.), (120, 0.), (141, 30.), (161, 0.)],
        );
        assert!(d.active().is_none());
        d.reconfigure();
        feed(&mut d, &[(162, 30.), (172, 30.), (181, 0.)]);
        assert!(d.active().is_none());
        feed(&mut d, &[(221, 1.), (222, 22.), (232, 24.)]);
        assert_ne!(d.active().unwrap().id, run.run.id);
    }
}

#[test]
fn counter_recovery_does_not_hide_a_mid_run_reset() {
    let mut d = Detector::default();
    feed(&mut d, &[(10, 40.), (20, 42.)]);
    let reset = Sample {
        kwh: Some(0.),
        ..reading(30, Some(50.))
    };
    assert!(d.observe(&CONFIG, &reset).is_none());
    feed(&mut d, &[(40, 51.), (50, 0.)]);
    let run = d.observe(&CONFIG, &reading(90, Some(0.))).unwrap();
    assert_eq!(run.ended_at.unwrap().timestamp(), 50);
    assert!(run.energy_kwh.is_none());
}

#[test]
fn an_expired_start_needs_fresh_confirmation_and_a_reset_counter_is_not_consumption() {
    let mut d = Detector::default();
    feed(&mut d, &[(1, 40.), (91, 50.)]);
    assert!(d.active().is_none());
    feed(&mut d, &[(101, 50.)]);
    let zero = Sample {
        kwh: Some(0.),
        ..reading(102, Some(1.))
    };
    assert!(d.observe(&CONFIG, &zero).is_none());
    let run = d.observe(&CONFIG, &reading(142, Some(0.))).unwrap();
    assert!(run.energy_kwh.is_none());
}

const SOURCE: Uuid = Uuid::from_u128(1);

async fn setup(pool: &PgPool) -> sqlx::Result<Uuid> {
    crate::migrate(pool).await.unwrap();
    sqlx::raw_sql("insert into places (id,kind,name) values (gen_random_uuid(),'dryer','Box');")
        .execute(pool)
        .await?;
    sqlx::query(
        "insert into place_climate_bindings
           (place_id,revision,device_id,device_name,source,source_id,power)
           select id,gen_random_uuid(),'plug','Outlet','supervisor',$1,'sensor.power'
           from places",
    )
    .bind(SOURCE)
    .execute(pool)
    .await?;
    sqlx::query(
        "insert into dryer_settings
           (place_id, enabled_at, start_watts, standby_watts, start_seconds, stop_seconds, detector)
           select id, now() - interval '5 minutes', 20, 2, 10, 20, $1 from places",
    )
    .bind(sqlx::types::Json(Detector::default()))
    .execute(pool)
    .await?;
    sqlx::query(
        "insert into spools (id, place_id, remaining_weight_grams, starting_weight_grams, bought_as)
           select gen_random_uuid(), id, 750, 1000, 'spool' from places;",
    )
    .execute(pool)
    .await?;
    sqlx::query_scalar("select id from places")
        .fetch_one(pool)
        .await
}

async fn publish(pool: &PgPool, at: Time, watts: f64) -> sqlx::Result<()> {
    sqlx::query(
        "insert into place_sensor_observations
         (place_id,revision,role,entity_id,source_id,value,unit,observed_at)
         select place_id,revision,'power',power,source_id,$1,'W',$2 from place_climate_bindings
         on conflict (place_id,role) do update set value = excluded.value, observed_at = excluded.observed_at",
    )
    .bind(watts)
    .bind(at)
    .execute(pool)
    .await?;
    Ok(())
}

async fn consume(pool: &PgPool, place: Uuid) -> sqlx::Result<Detector> {
    let mut tx = Pool::from(pool.clone()).begin().await?;
    let state = worker::advance(&mut tx, place, Some(SOURCE.into())).await?;
    tx.commit().await?;
    Ok(state)
}

#[tokio::test]
async fn power_first_in_a_host_snapshot_still_sees_energy_from_the_same_statement()
-> sqlx::Result<()> {
    let pg = test_support::postgres().await;
    let pool = &pg.pool;
    let place = setup(pool).await?;
    sqlx::query("update place_climate_bindings set energy = 'sensor.energy'")
        .execute(pool)
        .await?;
    // The host inserts or updates every bound role in a single statement.
    // Both the initial INSERT and ON CONFLICT path must see the full snapshot.
    for (age, watts, kwh) in [(60, 43., 7.1), (45, 41., 7.2), (30, 0., 7.3), (5, 0., 7.4)] {
        sqlx::query(
            "insert into place_sensor_observations
                (place_id, revision, role, entity_id, source_id, value, unit, observed_at)
             select b.place_id, b.revision, s.role, s.entity, b.source_id, s.reading, s.unit, $3
             from place_climate_bindings b cross join lateral (values
                 ('power', b.power, $1::float8, 'W'), ('energy', b.energy, $2::float8, 'kWh')
             ) s(role, entity, reading, unit)
             on conflict (place_id, role) do update set value = excluded.value,
                 observed_at = excluded.observed_at",
        )
        .bind(watts)
        .bind(kwh)
        .bind(Utc::now() - TimeDelta::seconds(age))
        .execute(pool)
        .await?;
    }
    consume(pool, place).await?;
    let energy: f64 = sqlx::query_scalar("select energy_kwh from dryer_sessions")
        .fetch_one(pool)
        .await?;
    assert!((energy - 0.2).abs() < 1e-9);
    Ok(())
}

#[tokio::test]
async fn silence_alone_marks_an_active_session_for_review_without_creating_history()
-> sqlx::Result<()> {
    let pg = test_support::postgres().await;
    let pool = &pg.pool;
    let place = setup(pool).await?;
    let start = Utc::now() - TimeDelta::seconds(140);
    publish(pool, start, 42.).await?;
    publish(pool, start + TimeDelta::seconds(10), 39.).await?;
    consume(pool, place).await?;
    let review: (String, Option<Time>, i64) = sqlx::query_as(
        "select reason, ended_at, (select count(*) from drying_entries) from dryer_sessions",
    )
    .fetch_one(pool)
    .await?;
    assert_eq!(review, ("interrupted".into(), None, 0));
    Ok(())
}

#[tokio::test]
async fn restart_preserves_each_visit_and_competing_consumers_finish_only_once() -> sqlx::Result<()>
{
    let pg = test_support::postgres().await;
    let pool = &pg.pool;
    let place = setup(pool).await?;
    let start = Utc::now() - TimeDelta::seconds(80);
    let at = |s| start + TimeDelta::seconds(s);
    sqlx::query("update dryer_visits set arrived_at = $1")
        .bind(at(-10))
        .execute(pool)
        .await?;
    publish(pool, start, 60.).await?;
    publish(pool, at(10), 50.).await?;
    let first = consume(pool, place).await?.active().unwrap().id;
    sqlx::query("update spools set place_id = null")
        .execute(pool)
        .await?;
    sqlx::query("update dryer_visits set left_at = $1")
        .bind(at(20))
        .execute(pool)
        .await?;
    sqlx::query("update spools set place_id = $1")
        .bind(place)
        .execute(pool)
        .await?;
    sqlx::query("update dryer_visits set arrived_at = $1 where left_at is null")
        .bind(at(30))
        .execute(pool)
        .await?;
    let restart = PgPool::connect(&pg.url).await?;
    assert_eq!(consume(&restart, place).await?.active().unwrap().id, first);
    publish(pool, at(45), 0.).await?;
    publish(pool, at(65), 0.).await?;
    tokio::try_join!(consume(&restart, place), consume(pool, place))?;
    let rows: Vec<(Uuid, i64)> = sqlx::query_as(
        "select automatic_session_id,duration_seconds from drying_entries order by started_at",
    )
    .fetch_all(pool)
    .await?;
    assert_eq!(rows, [(first, 20), (first, 15)]);
    // Replayed telemetry cannot append another session after a restart.
    publish(pool, start, 60.).await?;
    publish(pool, at(10), 50.).await?;
    assert!(consume(pool, place).await?.active().is_none());
    Ok(())
}
