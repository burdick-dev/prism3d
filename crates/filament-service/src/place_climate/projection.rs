//! Release adapter for the existing place sensor projection. All reads and writes
//! here use Filament's pool. Host orders source changes against calls to this adapter.

use std::{future::Future, pin::Pin, time::Duration};

use prism3d_contracts::host::{
    configuration_v1::SourceId,
    source_bindings_v1::{
        BindingPresence, BindingReadError, SourceBindings, SourceBindingsAccess,
        SourceBindingsGrant,
    },
};
use prism3d_home_assistant::place_sensors::{
    PlaceBinding, PlaceBindings, PlaceReading, PlaceSensors,
};
use sqlx::{PgPool, types::Json};
use uuid::Uuid;

type Query<'a, T> = Pin<Box<dyn Future<Output = sqlx::Result<T>> + Send + 'a>>;

/// Filament's place sensors for the release's Home Assistant monitor.
pub struct Sensors {
    pool: PgPool,
    source_access: SourceBindingsAccess,
}

impl Sensors {
    /// Register the Filament pool and the verifier for Host's reverse dependency check.
    #[must_use]
    pub fn new(pool: PgPool, source_access: SourceBindingsAccess) -> Self {
        Self {
            pool,
            source_access,
        }
    }
}

impl SourceBindings for Sensors {
    fn binding_presence<'a>(
        &'a self,
        grant: &'a SourceBindingsGrant,
        source: SourceId,
    ) -> Pin<Box<dyn Future<Output = Result<BindingPresence, BindingReadError>> + Send + 'a>> {
        Box::pin(async move {
            self.source_access.authorize(grant)?;
            let bound: bool = tokio::time::timeout(
                Duration::from_secs(5),
                sqlx::query_scalar(
                    "select exists (select from place_climate_bindings where source_id = $1)",
                )
                .bind(Uuid::from(source))
                .fetch_one(&self.pool),
            )
            .await
            .map_err(|error| {
                tracing::warn!(%error, "checking Filament sensor bindings timed out");
                BindingReadError::Unavailable
            })?
            .map_err(|error| {
                tracing::warn!(%error, "Filament sensor bindings could not be verified");
                BindingReadError::Unavailable
            })?;
            Ok(if bound {
                BindingPresence::Bound
            } else {
                BindingPresence::Clear
            })
        })
    }
}

impl PlaceSensors for Sensors {
    fn bindings<'a>(&'a self, source: SourceId, address: &'a str) -> Query<'a, PlaceBindings> {
        Box::pin(async move {
            let rows = sqlx::query_as(
                "select place_id, revision, device_id, humidity, temperature, power, energy
                 from place_climate_bindings where source_id = $1 and source = $2",
            )
            .bind(Uuid::from(source))
            .bind(address)
            .fetch_all(&self.pool)
            .await?;
            Ok(rows.into_iter().collect())
        })
    }

    fn publish<'a>(
        &'a self,
        source: SourceId,
        address: &'a str,
        readings: Vec<PlaceReading>,
    ) -> Query<'a, PlaceBindings> {
        Box::pin(publish(&self.pool, source.into(), address, readings))
    }

    fn reset<'a>(&'a self, source: SourceId, address: &'a str) -> Query<'a, PlaceBindings> {
        Box::pin(reset(&self.pool, source.into(), address))
    }

    fn forget(&self, source: SourceId) -> Query<'_, ()> {
        Box::pin(forget(&self.pool, source.into()))
    }
}

async fn publish(
    pool: &PgPool,
    source: Uuid,
    address: &str,
    readings: Vec<PlaceReading>,
) -> sqlx::Result<PlaceBindings> {
    let mut tx = pool.begin().await?;
    sqlx::query("set local statement_timeout = '5s'")
        .execute(&mut *tx)
        .await?;
    let current: Vec<PlaceBinding> = sqlx::query_as(
        "select place_id, revision, device_id, humidity, temperature, power, energy
         from place_climate_bindings where source_id = $1 and source = $2 for share",
    )
    .bind(source)
    .bind(address)
    .fetch_all(&mut *tx)
    .await?;
    // Re-check exact bindings, taking a lock even if this is the first sample
    // for a role. Revocation must also wait for an already dispatched commit.
    sqlx::query(
        "insert into place_sensor_observations
             (place_id, revision, role, entity_id, value, unit, source_id)
         select o.*, $2 from jsonb_to_recordset($1) as o(
             place_id uuid, revision uuid, role text, entity_id text, value float8, unit text)
         join place_climate_bindings b using (place_id, revision)
         where b.source_id = $2 and b.source = $3 and o.entity_id = case o.role
             when 'humidity' then b.humidity when 'temperature' then b.temperature
             when 'power' then b.power when 'energy' then b.energy end
         for share of b
         on conflict (place_id, role) do update set
             revision = excluded.revision, entity_id = excluded.entity_id,
             value = excluded.value, unit = excluded.unit, source_id = excluded.source_id,
             observed_at = excluded.observed_at",
    )
    .bind(Json(readings))
    .bind(source)
    .bind(address)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(current.into_iter().collect())
}

async fn reset(pool: &PgPool, source: Uuid, address: &str) -> sqlx::Result<PlaceBindings> {
    let mut tx = pool.begin().await?;
    sqlx::query("set local statement_timeout = '5s'")
        .execute(&mut *tx)
        .await?;
    let current: Vec<PlaceBinding> = sqlx::query_as(
        "select place_id, revision, device_id, humidity, temperature, power, energy
         from place_climate_bindings where source_id = $1 and source = $2 for no key update",
    )
    .bind(source)
    .bind(address)
    .fetch_all(&mut *tx)
    .await?;
    sqlx::query(
        "update place_sensor_observations
         set value = null, unit = null, observed_at = clock_timestamp()
         where source_id = $1 and value is not null",
    )
    .bind(source)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(current.into_iter().collect())
}

async fn forget(pool: &PgPool, source: Uuid) -> sqlx::Result<()> {
    let mut tx = pool.begin().await?;
    sqlx::query("set local statement_timeout = '5s'")
        .execute(&mut *tx)
        .await?;
    // A cancelled publisher may already be committing a row not yet visible.
    // Wait for its binding locks before deleting the source's projection.
    sqlx::query("select from place_climate_bindings where source_id = $1 for no key update")
        .bind(source)
        .execute(&mut *tx)
        .await?;
    sqlx::query("delete from place_sensor_observations where source_id = $1")
        .bind(source)
        .execute(&mut *tx)
        .await?;
    tx.commit().await
}
