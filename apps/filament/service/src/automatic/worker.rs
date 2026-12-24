//! Consume the durable inbox under the dryer's row lock. Restarting either
//! host, or running two consumers, cannot project the same observation twice.

use crate::database::{Pool, Transaction, query_pool, query_tx};
use std::time::Duration;

use sea_query::{BinOper, Expr, ExprTrait, JoinType, LockType, Order, Query};
use sqlx::types::Json;
use uuid::Uuid;

use super::detector::{Detector, Finished, Sample};
use super::{Config, Span, Time, Visit, assisted, history, store};
use crate::place_climate::{MeterScope, Sources};

pub(crate) async fn watch(pool: Pool, sources: Sources) {
    let mut tick = tokio::time::interval(Duration::from_secs(1));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        tokio::select! {
            () = pool.closed() => return,
            _ = tick.tick() => {}
        }
        if let Err(error) = scan(&pool, &sources).await {
            tracing::warn!(%error, "could not check automatic dryers");
        }
    }
}

async fn scan(pool: &Pool, sources: &Sources) -> sqlx::Result<()> {
    for place in pending_places(pool).await? {
        let source = match sources.meter_source().await {
            Ok(source) => source,
            Err(error) => {
                tracing::warn!(%error, "could not verify the automatic dryer's meter source");
                continue;
            }
        };
        let mut tx = pool.begin().await?;
        match advance(&mut tx, place, source.scope()).await {
            Ok(_) => tx.commit().await?,
            Err(error) => tracing::warn!(%error, "could not advance automatic dryer"),
        }
    }
    Ok(())
}

async fn pending_places(pool: &Pool) -> sqlx::Result<Vec<Uuid>> {
    let pending = Query::select()
        .expr(Expr::cust("1"))
        .from("dryer_samples")
        .and_where(Expr::col("place_id").equals(("d", "place_id")))
        .take();
    let departed = Query::select()
        .expr(Expr::cust("1"))
        .from("dryer_visits")
        .and_where(Expr::col("place_id").equals(("d", "place_id")))
        .and_where(Expr::col("left_at").is_not_null())
        .take();
    query_pool!(
        pool,
        Query::select()
            .column(("d", "place_id"))
            .from_as("dryer_settings", "d")
            .and_where(
                Expr::col(("d", "tracking"))
                    .or(Expr::exists(pending))
                    .or(Expr::exists(departed)),
            ),
        query_scalar_with,
        fetch_all
    )
}

#[derive(sqlx::FromRow)]
pub(super) struct Settings {
    #[sqlx(flatten)]
    pub config: Config,
    pub detector: Json<Detector>,
}

pub(super) async fn advance(
    db: &mut Transaction<'_>,
    place: Uuid,
    meter: MeterScope,
) -> sqlx::Result<Detector> {
    let settings = store::settings(db, place, Some(LockType::Update)).await?;
    let Some(settings) = settings else {
        return Ok(Detector::default());
    };
    let mut detector = settings.detector.0;
    let samples = drain_samples(db, place).await?;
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
    query_tx!(
        db,
        Query::delete()
            .from_table("dryer_visits")
            .and_where(Expr::col("place_id").eq(place))
            .and_where(Expr::col("left_at").lte(detector.retain_visits_since().unwrap_or(now))),
        query_with,
        execute
    )?;
    Ok(detector)
}

async fn drain_samples(db: &mut Transaction<'_>, place: Uuid) -> sqlx::Result<Vec<Sample>> {
    #[derive(sqlx::FromRow)]
    struct Pending {
        seq: i64,
        #[sqlx(flatten)]
        sample: Sample,
    }

    let mut samples: Vec<Pending> = query_tx!(
        db,
        Query::delete()
            .from_table("dryer_samples")
            .and_where(Expr::col("place_id").eq(place))
            .returning(Query::returning().columns([
                "seq",
                "at",
                "meter",
                "watts",
                "energy_meter",
                "kwh"
            ])),
        query_as_with,
        fetch_all
    )?;
    // RETURNING has no guaranteed order, including for samples at the same instant.
    samples.sort_unstable_by_key(|pending| (pending.sample.at, pending.seq));
    Ok(samples.into_iter().map(|pending| pending.sample).collect())
}

pub(super) async fn save(
    db: &mut Transaction<'_>,
    place: Uuid,
    detector: &Detector,
) -> sqlx::Result<()> {
    let state = store::encode_json(detector)?;
    query_tx!(
        db,
        Query::update()
            .table("dryer_settings")
            .value("detector", state.clone())
            .value("tracking", detector.retain_visits_since().is_some())
            .and_where(Expr::col("place_id").eq(place))
            .and_where(Expr::col("detector").binary(BinOper::Custom("IS DISTINCT FROM"), state)),
        query_with,
        execute
    )?;
    Ok(())
}

pub(super) async fn visits(
    db: &mut Transaction<'_>,
    place: Uuid,
    start: Time,
) -> sqlx::Result<Vec<Visit>> {
    let engine = db.engine();
    query_tx!(
        db,
        Query::select()
            .column(("s", "code"))
            .expr_as(
                store::visit_start(engine, Expr::col(("v", "arrived_at")), start),
                "started_at",
            )
            .expr_as(Expr::col(("v", "left_at")), "ended_at")
            .from_as("dryer_visits", "v")
            .join_as(
                JoinType::InnerJoin,
                "spools",
                "s",
                Expr::col(("s", "id")).equals(("v", "spool_id")),
            )
            .and_where(Expr::col(("v", "place_id")).eq(place))
            .and_where(
                Expr::col(("v", "left_at"))
                    .is_null()
                    .or(Expr::col(("v", "left_at")).gt(start)),
            )
            .order_by("started_at", Order::Asc)
            .order_by(("s", "code"), Order::Asc),
        query_as_with,
        fetch_all
    )
}

async fn record(db: &mut Transaction<'_>, place: Uuid, finished: Finished) -> sqlx::Result<()> {
    if assisted::reconcile(db, place, &finished).await? {
        return Ok(());
    }
    let start = finished.run.started();
    let mut suggestions = Vec::new();
    let mut spans: Vec<Span> = Vec::new();
    let reason = if let Some(end) = finished.ended_at {
        spans = completed_visits(db, place, start, end).await?;
        spans.is_empty().then_some("unassigned")
    } else {
        suggestions = visits(db, place, start).await?;
        // If processing was delayed, stock may have moved after the last
        // good reading. Do not suggest later arrivals for this session.
        suggestions.retain(|visit| visit.started_at <= finished.run.last_reading());
        Some("interrupted")
    };
    save_finished(db, place, &finished, reason, suggestions).await?;
    history::replace(db, finished.run.id, place, &spans).await
}

async fn completed_visits(
    db: &mut Transaction<'_>,
    place: Uuid,
    start: Time,
    end: Time,
) -> sqlx::Result<Vec<Span>> {
    let engine = db.engine();
    query_tx!(
        db,
        Query::select()
            .column("spool_id")
            .expr_as(
                store::visit_start(engine, Expr::col("arrived_at"), start),
                "started_at",
            )
            .expr_as(
                store::visit_end(engine, Expr::col("left_at"), end),
                "ended_at",
            )
            .from("dryer_visits")
            .and_where(Expr::col("place_id").eq(place))
            .and_where(Expr::col("arrived_at").lt(end))
            .and_where(
                Expr::col("left_at").is_null().or(Expr::col("left_at")
                    .gt(start)
                    .and(Expr::col("left_at").gt(Expr::col("arrived_at")))),
            ),
        query_as_with,
        fetch_all
    )
}

async fn save_finished(
    db: &mut Transaction<'_>,
    place: Uuid,
    finished: &Finished,
    reason: Option<&str>,
    suggestions: Vec<Visit>,
) -> sqlx::Result<()> {
    let start = finished.run.started();
    query_tx!(
        db,
        Query::insert()
            .into_table("dryer_sessions")
            .columns([
                "id",
                "place_id",
                "detected_start",
                "detected_end",
                "started_at",
                "ended_at",
                "peak_watts",
                "energy_kwh",
                "reason",
                "suggestions",
                "last_reading",
                "meter_revision",
            ])
            .values_panic([
                finished.run.id.into(),
                place.into(),
                start.into(),
                finished.ended_at.into(),
                start.into(),
                finished.ended_at.into(),
                finished.run.peak_watts.into(),
                finished.energy_kwh.into(),
                reason.into(),
                store::encode_json(suggestions)?.into(),
                finished.run.last_reading().into(),
                finished.run.meter.into(),
            ]),
        query_with,
        execute
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use prism3d_contracts::host::configuration_v1::bind_source_configuration;
    use prism3d_host::HostSourceConfiguration;
    use sqlx::PgPool;

    use super::*;

    #[tokio::test]
    async fn an_unavailable_source_does_not_consume_pending_measurements() {
        let (host, inventory) =
            tokio::join!(test_support::host_database(), test_support::postgres());
        crate::migrate(&inventory.pool).await.unwrap();
        let (grant, access) = bind_source_configuration();
        let sources = Sources::from_release(
            Arc::new(HostSourceConfiguration::new(
                host.pool.clone().into(),
                access,
            )),
            grant,
        );
        let place = pending_sample(&inventory.pool).await;
        let pool = Pool::from(inventory.pool.clone());
        sqlx::query("alter table home_assistant_connection rename to source_unavailable")
            .execute(&host.pool)
            .await
            .unwrap();
        scan(&pool, &sources).await.unwrap();
        assert_eq!(sample_count(&inventory.pool, place).await, 1);
        sqlx::query("alter table source_unavailable rename to home_assistant_connection")
            .execute(&host.pool)
            .await
            .unwrap();
        scan(&pool, &sources).await.unwrap();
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
