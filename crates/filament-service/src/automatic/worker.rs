//! Consume the durable inbox under the dryer's row lock. Restarting either
//! host, or running two consumers, cannot project the same observation twice.

use std::time::Duration;

use sea_query::{
    BinOper, CommonTableExpression, Expr, ExprTrait, Func, JoinType, LockType, Order,
    PostgresQueryBuilder, Query,
};
use sea_query_sqlx::SqlxBinder;
use sqlx::{AssertSqlSafe, PgConnection, PgPool, types::Json};
use uuid::Uuid;

use super::detector::{Detector, Finished, Sample};
use super::{Config, Span, Time, Visit, assisted, history, store};
use crate::place_climate::{MeterScope, Sources};

pub(crate) async fn watch(pool: PgPool, sources: Sources) {
    let mut tick = tokio::time::interval(Duration::from_secs(1));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        tokio::select! {
            () = pool.close_event() => return,
            _ = tick.tick() => {}
        }
        if let Err(error) = scan(&pool, &sources).await {
            tracing::warn!(%error, "could not check automatic dryers");
        }
    }
}

async fn scan(pool: &PgPool, sources: &Sources) -> sqlx::Result<()> {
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
    let (sql, args) = Query::select()
        .column(("d", "place_id"))
        .from_as("dryer_settings", "d")
        .and_where(
            Expr::col(("d", "tracking"))
                .or(Expr::exists(pending))
                .or(Expr::exists(departed)),
        )
        .build_sqlx(PostgresQueryBuilder);
    let places: Vec<Uuid> = sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_all(pool)
        .await?;
    for place in places {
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
    let (sql, args) = Query::delete()
        .from_table("dryer_visits")
        .and_where(Expr::col("place_id").eq(place))
        .and_where(Expr::col("left_at").lte(detector.retain_visits_since().unwrap_or(now)))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(db)
        .await?;
    Ok(detector)
}

async fn drain_samples(db: &mut PgConnection, place: Uuid) -> sqlx::Result<Vec<Sample>> {
    const READINGS: [&str; 5] = ["at", "meter", "watts", "energy_meter", "kwh"];
    let deleted = Query::delete()
        .from_table("dryer_samples")
        .and_where(Expr::col("place_id").eq(place))
        .returning(Query::returning().columns(READINGS.into_iter().chain(["seq"])))
        .take();
    let pending = CommonTableExpression::new()
        .table_name("pending")
        .query(deleted)
        .to_owned();
    let (sql, args) = Query::select()
        .with_cte(pending)
        .columns(READINGS)
        .from("pending")
        .order_by("at", Order::Asc)
        .order_by("seq", Order::Asc)
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_all(db)
        .await
}

pub(super) async fn save(
    db: &mut PgConnection,
    place: Uuid,
    detector: &Detector,
) -> sqlx::Result<()> {
    let state = store::encode_json(detector)?;
    let (sql, args) = Query::update()
        .table("dryer_settings")
        .value("detector", state.clone())
        .value("tracking", detector.retain_visits_since().is_some())
        .and_where(Expr::col("place_id").eq(place))
        .and_where(Expr::col("detector").binary(BinOper::Custom("IS DISTINCT FROM"), state))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(db)
        .await?;
    Ok(())
}

pub(super) async fn visits(
    db: &mut PgConnection,
    place: Uuid,
    start: Time,
) -> sqlx::Result<Vec<Visit>> {
    let (sql, args) = Query::select()
        .column(("s", "code"))
        .expr_as(
            Func::greatest([Expr::col(("v", "arrived_at")), Expr::val(start)]),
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
        .order_by(("s", "code"), Order::Asc)
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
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
    db: &mut PgConnection,
    place: Uuid,
    start: Time,
    end: Time,
) -> sqlx::Result<Vec<Span>> {
    let (sql, args) = Query::select()
        .column("spool_id")
        .expr_as(
            Func::greatest([Expr::col("arrived_at"), Expr::val(start)]),
            "started_at",
        )
        .expr_as(
            Func::least([Expr::col("left_at"), Expr::val(end)]),
            "ended_at",
        )
        .from("dryer_visits")
        .and_where(Expr::col("place_id").eq(place))
        .and_where(Expr::col("arrived_at").lt(end))
        .and_where(
            Expr::col("left_at").is_null().or(Expr::col("left_at")
                .gt(start)
                .and(Expr::col("left_at").gt(Expr::col("arrived_at")))),
        )
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_all(db)
        .await
}

async fn save_finished(
    db: &mut PgConnection,
    place: Uuid,
    finished: &Finished,
    reason: Option<&str>,
    suggestions: Vec<Visit>,
) -> sqlx::Result<()> {
    let start = finished.run.started();
    let (sql, args) = Query::insert()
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
        ])
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(db)
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use prism3d_contracts::host::configuration_v1::bind_source_configuration;
    use prism3d_host::PostgresSourceConfiguration;

    use super::*;

    #[tokio::test]
    async fn an_unavailable_source_does_not_consume_pending_measurements() {
        let (host, inventory) =
            tokio::join!(test_support::host_database(), test_support::postgres());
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
        scan(&inventory.pool, &sources).await.unwrap();
        assert_eq!(sample_count(&inventory.pool, place).await, 1);
        sqlx::query("alter table source_unavailable rename to home_assistant_connection")
            .execute(&host.pool)
            .await
            .unwrap();
        scan(&inventory.pool, &sources).await.unwrap();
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
