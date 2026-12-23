//! One monitor-owned subscription per active host, independent of browser sessions.
//! State changes wake a validated snapshot; their payload never supplies a measurement.

pub(crate) mod storage;
#[cfg(test)]
pub(crate) mod tests;

use std::{collections::HashSet, time::Duration};

use sqlx::PgPool;
use sqlx::types::chrono::{DateTime, Utc};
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

/// Read only the shared projection, never the host credential. Expire readings
/// after three missed refreshes even if the publisher crashed without clearing.
pub async fn current_readings(pool: &PgPool, place_id: Uuid) -> sqlx::Result<Vec<SensorReading>> {
    sqlx::query_as(
        "select o.role, o.value, o.unit, o.observed_at, o.revision
         from place_sensor_observations o
         join place_climate_bindings b using (place_id, revision, source_id)
         join home_assistant_source s on s.source_id = b.source_id and s.url = b.source
         where o.place_id = $1 and o.value is not null and o.unit is not null
           and o.observed_at > clock_timestamp() - interval '90 seconds'
           and o.entity_id = case o.role
               when 'humidity' then b.humidity when 'temperature' then b.temperature
               when 'power' then b.power when 'energy' then b.energy end
         order by o.role",
    )
    .bind(place_id)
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
