//! Consume the durable inbox under the dryer's row lock. Restarting either
//! host, or running two consumers, cannot project the same observation twice.

use std::time::Duration;

use sqlx::{PgConnection, PgPool, types::Json};
use uuid::Uuid;

use super::detector::{Detector, Finished, Sample};
use super::{Config, Span, Time, Visit, assisted, history, store};
use crate::place_climate::{MeterScope, MeterSource, Sources};

pub async fn watch(pool: PgPool) {
    run(pool, None).await;
}

pub(crate) async fn watch_with_sources(pool: PgPool, sources: Sources) {
    run(pool, Some(sources)).await;
}

async fn run(pool: PgPool, sources: Option<Sources>) {
    let mut tick = tokio::time::interval(Duration::from_secs(1));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        tokio::select! {
            () = pool.close_event() => return,
            _ = tick.tick() => {}
        }
        if let Err(error) = scan(&pool, sources.as_ref()).await {
            tracing::warn!(%error, "could not check automatic dryers");
        }
    }
}

async fn scan(pool: &PgPool, sources: Option<&Sources>) -> sqlx::Result<()> {
    let places: Vec<Uuid> = sqlx::query_scalar(
        "select place_id from dryer_settings d where tracking
         or exists (select from dryer_samples s where s.place_id = d.place_id)
         or exists (select from dryer_visits v where v.place_id = d.place_id and left_at is not null)",
    )
    .fetch_all(pool)
    .await?;
    for place in places {
        let Some(source) = current_meter(sources).await else {
            continue;
        };
        let mut tx = pool.begin().await?;
        match advance(&mut tx, place, source.scope()).await {
            Ok(_) => tx.commit().await?,
            Err(error) => tracing::warn!(%error, "could not advance automatic dryer"),
        }
    }
    Ok(())
}

async fn current_meter(sources: Option<&Sources>) -> Option<MeterSource> {
    let Some(sources) = sources else {
        return Some(MeterSource::Shared);
    };
    match sources.meter_source().await {
        Ok(source) => Some(source),
        Err(error) => {
            tracing::warn!(%error, "could not verify the automatic dryer's meter source");
            None
        }
    }
}

#[derive(sqlx::FromRow)]
pub(super) struct Settings {
    #[sqlx(flatten)]
    pub config: Config,
    pub detector: Json<Detector>,
}

pub(super) async fn advance(
    db: &mut PgConnection,
    place: Uuid,
    meter: MeterScope,
) -> sqlx::Result<Detector> {
    let settings: Option<Settings> =
        sqlx::query_as("select * from dryer_settings where place_id = $1 for update")
            .bind(place)
            .fetch_optional(&mut *db)
            .await?;
    let Some(settings) = settings else {
        return Ok(Detector::default());
    };
    let mut detector = settings.detector.0;
    let samples: Vec<Sample> = sqlx::query_as(
        "with pending as (delete from dryer_samples where place_id = $1 returning *)
         select * from pending order by at, seq",
    )
    .bind(place)
    .fetch_all(&mut *db)
    .await?;
    for sample in &samples {
        if let Some(run) = detector.observe(&settings.config, sample) {
            record(db, place, run).await?;
        }
    }
    let (now, meter) = store::clock_and_meter(db, place, meter).await?;
    if let Some(run) = detector.expire(now, meter) {
        record(db, place, run).await?;
    }
    save(db, place, &detector).await?;
    sqlx::query("delete from dryer_visits where place_id = $1 and left_at <= $2")
        .bind(place)
        .bind(detector.retain_visits_since().unwrap_or(now))
        .execute(db)
        .await?;
    Ok(detector)
}

pub(super) async fn save(
    db: &mut PgConnection,
    place: Uuid,
    detector: &Detector,
) -> sqlx::Result<()> {
    sqlx::query(
        "update dryer_settings set detector = $2, tracking = $3
         where place_id = $1 and detector is distinct from $2",
    )
    .bind(place)
    .bind(Json(detector))
    .bind(detector.retain_visits_since().is_some())
    .execute(db)
    .await?;
    Ok(())
}

pub(super) async fn visits(
    db: &mut PgConnection,
    place: Uuid,
    start: Time,
) -> sqlx::Result<Vec<Visit>> {
    sqlx::query_as(
        "select s.code, greatest(v.arrived_at, $2) as started_at, v.left_at as ended_at
         from dryer_visits v join spools s on s.id = v.spool_id
         where v.place_id = $1 and (v.left_at is null or v.left_at > $2)
         order by started_at, s.code",
    )
    .bind(place)
    .bind(start)
    .fetch_all(db)
    .await
}

async fn record(db: &mut PgConnection, place: Uuid, finished: Finished) -> sqlx::Result<()> {
    if assisted::reconcile(db, place, &finished).await? {
        return Ok(());
    }
    let start = finished.run.started();
    let mut suggestions = Vec::new();
    let mut spans: Vec<Span> = Vec::new();
    let reason = if let Some(end) = finished.ended_at {
        spans = sqlx::query_as(
            "select spool_id, greatest(arrived_at, $2) as started_at, least(left_at, $3) as ended_at
             from dryer_visits where place_id = $1 and arrived_at < $3
             and (left_at is null or left_at > $2) and (left_at is null or left_at > arrived_at)",
        )
        .bind(place)
        .bind(start)
        .bind(end)
        .fetch_all(&mut *db)
        .await?;
        spans.is_empty().then_some("unassigned")
    } else {
        suggestions = visits(db, place, start).await?;
        // If processing was delayed, stock may have moved after the last
        // good reading. Do not suggest later arrivals for this session.
        suggestions.retain(|visit| visit.started_at <= finished.run.last_reading());
        Some("interrupted")
    };
    sqlx::query(
        "insert into dryer_sessions (id, place_id, detected_start, detected_end, started_at,
            ended_at, peak_watts, energy_kwh, reason, suggestions, last_reading, meter_revision)
         values ($1, $2, $3, $4, $3, $4, $5, $6, $7, $8, $9, $10)",
    )
    .bind(finished.run.id)
    .bind(place)
    .bind(start)
    .bind(finished.ended_at)
    .bind(finished.run.peak_watts)
    .bind(finished.energy_kwh)
    .bind(reason)
    .bind(Json(suggestions))
    .bind(finished.run.last_reading())
    .bind(finished.run.meter)
    .execute(&mut *db)
    .await?;
    history::replace(db, finished.run.id, place, &spans).await
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use prism3d_contracts::host::configuration_v1::bind_source_configuration;
    use prism3d_host::PostgresSourceConfiguration;

    use super::*;

    #[tokio::test]
    async fn an_unavailable_source_does_not_consume_pending_measurements() {
        let (host, inventory) = tokio::join!(
            test_support::migrated_by_prism3d(),
            test_support::postgres()
        );
        crate::migrate(&inventory.pool).await.unwrap();
        let (grant, access) = bind_source_configuration();
        let sources = Sources::from_release(
            Arc::new(PostgresSourceConfiguration::new(host.pool.clone(), access)),
            grant,
        );
        let place = pending_sample(&inventory.pool).await;
        sqlx::query("alter table home_assistant_connection rename to source_unavailable")
            .execute(&host.pool)
            .await
            .unwrap();
        scan(&inventory.pool, Some(&sources)).await.unwrap();
        assert_eq!(sample_count(&inventory.pool, place).await, 1);
        sqlx::query("alter table source_unavailable rename to home_assistant_connection")
            .execute(&host.pool)
            .await
            .unwrap();
        scan(&inventory.pool, Some(&sources)).await.unwrap();
        assert_eq!(sample_count(&inventory.pool, place).await, 0);
    }

    async fn pending_sample(pool: &PgPool) -> Uuid {
        let place: Uuid = sqlx::query_scalar(
            "insert into places (id, kind, name) values (gen_random_uuid(), 'dryer', 'Fixture')
             returning id",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        sqlx::query(
            "insert into dryer_settings (place_id, start_watts, standby_watts, start_seconds, stop_seconds, detector)
             values ($1, 20, 2, 10, 40, $2)",
        ).bind(place).bind(Json(Detector::default())).execute(pool).await.unwrap();
        sqlx::query(
            "insert into dryer_samples (place_id, at, meter, watts)
             values ($1, now(), gen_random_uuid(), 50)",
        )
        .bind(place)
        .execute(pool)
        .await
        .unwrap();
        place
    }

    async fn sample_count(pool: &PgPool, place: Uuid) -> i64 {
        sqlx::query_scalar("select count(*) from dryer_samples where place_id = $1")
            .bind(place)
            .fetch_one(pool)
            .await
            .unwrap()
    }
}
