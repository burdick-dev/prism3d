//! One monitor-owned subscription per active host, independent of browser sessions.
//! State changes wake a validated snapshot; their payload never supplies a measurement.

pub(crate) mod storage;
#[cfg(test)]
pub(crate) mod tests;

use std::{collections::HashSet, time::Duration};

use sea_query::{Expr, ExprTrait, JoinType, Order, PostgresQueryBuilder, Query};
use sea_query_sqlx::SqlxBinder;
use sqlx::types::chrono::{DateTime, Utc};
use sqlx::{AssertSqlSafe, PgPool};
use tokio::sync::{Notify, watch};
use tokio::time::{Instant, sleep, timeout_at};
use uuid::Uuid;

use self::storage::{Bindings, Source, entities};
use crate::client::{self, subscription::Subscription};
use crate::place_sensors::Places;
use crate::store::Connection;

const IDLE_CHECK: Duration = Duration::from_secs(5);
const FIRST_RETRY: Duration = Duration::from_secs(5);
const MAX_RETRY: Duration = Duration::from_secs(60);
const REFRESH: Duration = Duration::from_secs(30);
const MIN_REFRESH: Duration = Duration::from_secs(1);

/// A current measurement from the device bound to this place. Missing roles
/// are unavailable, not zero. The binding revision identifies reassignments.
#[derive(Debug, sqlx::FromRow)]
pub struct SensorReading {
    pub role: String,
    pub value: f64,
    pub unit: String,
    pub observed_at: DateTime<Utc>,
    pub revision: Uuid,
}

/// Read the legacy shared Filament projection, never the Host credential.
/// Expire readings after three missed refreshes even if the publisher crashed.
///
/// # Errors
/// Returns a database error if the shared projection cannot be read.
pub async fn current_readings(pool: &PgPool, place_id: Uuid) -> sqlx::Result<Vec<SensorReading>> {
    let role = Expr::col(("o", "role"));
    let bound_entity = Expr::case(role.clone().eq("humidity"), Expr::col(("b", "humidity")))
        .case(
            role.clone().eq("temperature"),
            Expr::col(("b", "temperature")),
        )
        .case(role.clone().eq("power"), Expr::col(("b", "power")))
        .case(role.eq("energy"), Expr::col(("b", "energy")));
    let (sql, args) = Query::select()
        .columns(["role", "value", "unit", "observed_at", "revision"].map(|col| ("o", col)))
        .from_as("place_sensor_observations", "o")
        .join_as(
            JoinType::InnerJoin,
            "place_climate_bindings",
            "b",
            Expr::col(("o", "place_id"))
                .equals(("b", "place_id"))
                .and(Expr::col(("o", "revision")).equals(("b", "revision")))
                .and(Expr::col(("o", "source_id")).equals(("b", "source_id"))),
        )
        .join_as(
            JoinType::InnerJoin,
            "home_assistant_source",
            "s",
            Expr::col(("s", "source_id"))
                .equals(("b", "source_id"))
                .and(Expr::col(("s", "url")).equals(("b", "source"))),
        )
        .and_where(Expr::col(("o", "place_id")).eq(place_id))
        .and_where(Expr::col(("o", "value")).is_not_null())
        .and_where(Expr::col(("o", "unit")).is_not_null())
        // Use PostgreSQL's wall clock, not the start of the transaction.
        .and_where(
            Expr::col(("o", "observed_at"))
                .gt(Expr::cust("clock_timestamp() - interval '90 seconds'")),
        )
        .and_where(Expr::col(("o", "entity_id")).eq(bound_entity))
        .order_by(("o", "role"), Order::Asc)
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_all(pool)
        .await
}

#[derive(Debug, thiserror::Error)]
enum Error {
    #[error("Home Assistant subscription failed: {}", .0.reason())]
    Provider(client::Error),
    #[error("Home Assistant observations database error: {0}")]
    Database(#[from] sqlx::Error),
}

impl From<client::Error> for Error {
    fn from(error: client::Error) -> Self {
        Self::Provider(error)
    }
}

pub(crate) async fn run(pool: PgPool, places: Places, connection: Connection, revision: Uuid) {
    let mut retry = FIRST_RETRY;
    loop {
        let started = Instant::now();
        match session(&pool, &places, &connection, revision).await {
            Ok(()) => {
                retry = FIRST_RETRY;
                sleep(IDLE_CHECK).await;
            }
            Err(error) => {
                if started.elapsed() >= REFRESH {
                    retry = FIRST_RETRY;
                }
                tracing::warn!(%error, ?retry, "retrying Home Assistant observations");
                sleep(retry).await;
                retry = (retry * 2).min(MAX_RETRY);
            }
        }
    }
}

pub(crate) async fn invalidate(pool: &PgPool, places: &Places, revision: Uuid) {
    if matches!(places, Places::Absent) {
        return;
    }
    if let Err(error) = Source::reset(pool, places, revision).await {
        tracing::warn!(%error, "could not mark Home Assistant observations unavailable");
    }
}

async fn session(
    pool: &PgPool,
    places: &Places,
    connection: &Connection,
    revision: Uuid,
) -> Result<(), Error> {
    let Some((source, bindings)) = Source::reset(pool, places, revision).await? else {
        return Ok(());
    };
    let subscription = Subscription::connect(connection).await?;
    let (filter, bound) = watch::channel(entities(&bindings));
    let changed = Notify::new();
    // Keep draining events and checking the heartbeat even during slow provider
    // reads. Disconnect cancels an in-flight snapshot; no detached tasks survive.
    let result = tokio::select! {
        result = listen(subscription, bound, &changed) => result.map_err(Error::from),
        result = snapshots(connection, &source, bindings, filter, &changed) => result,
    };
    if result.is_err() {
        Source::reset(pool, places, revision).await?;
    }
    result
}

async fn listen(
    subscription: Subscription,
    bound: watch::Receiver<HashSet<String>>,
    changed: &Notify,
) -> Result<(), client::Error> {
    subscription
        .listen(|id| {
            if bound.borrow().contains(id) {
                changed.notify_one();
            }
        })
        .await
}

async fn snapshots(
    connection: &Connection,
    source: &Source<'_>,
    mut bindings: Bindings,
    filter: watch::Sender<HashSet<String>>,
    changed: &Notify,
) -> Result<(), Error> {
    loop {
        let current = source
            .publish(&bindings, &client::device_readings(connection).await?)
            .await?;
        if current.is_empty() {
            return Ok(());
        }
        if current != bindings {
            filter.send_replace(entities(&current));
            bindings = current;
            changed.notify_one();
        }
        next_refresh(changed).await;
    }
}

async fn next_refresh(changed: &Notify) {
    // Notify stores just one permit, including for events during the read.
    // A quiet socket still gets a refresh for lost changes and binding edits.
    let deadline = Instant::now() + REFRESH;
    sleep(MIN_REFRESH).await;
    let _ = timeout_at(deadline, changed.notified()).await;
}
