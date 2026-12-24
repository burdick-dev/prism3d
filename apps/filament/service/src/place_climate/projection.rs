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
use sea_query::{Expr, ExprTrait, Func, LockType, PostgresQueryBuilder, Query as Statement};
use sea_query_sqlx::SqlxBinder;
use sqlx::{AssertSqlSafe, PgConnection, PgExecutor, PgPool, types::Json};
use uuid::Uuid;

use super::store::BINDINGS;

const OBSERVATIONS: &str = "place_sensor_observations";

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
                binding_exists(&self.pool, source.into()),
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
        Box::pin(bindings(&self.pool, source.into(), address, None))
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

async fn binding_exists(pool: &PgPool, source: Uuid) -> sqlx::Result<bool> {
    let bindings = Statement::select()
        .expr(Expr::cust("1"))
        .from(BINDINGS)
        .and_where(Expr::col("source_id").eq(source))
        .take();
    let (sql, args) = Statement::select()
        .expr(Expr::exists(bindings))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_one(pool)
        .await
}

async fn bindings(
    executor: impl PgExecutor<'_>,
    source: Uuid,
    address: &str,
    lock: Option<LockType>,
) -> sqlx::Result<PlaceBindings> {
    let mut query = Statement::select();
    query
        .columns([
            "place_id",
            "revision",
            "device_id",
            "humidity",
            "temperature",
            "power",
            "energy",
        ])
        .from(BINDINGS)
        .and_where(Expr::col("source_id").eq(source))
        .and_where(Expr::col("source").eq(address));
    if let Some(lock) = lock {
        query.lock(lock);
    }
    let (sql, args) = query.build_sqlx(PostgresQueryBuilder);
    let rows: Vec<PlaceBinding> = sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_all(executor)
        .await?;
    Ok(rows.into_iter().collect())
}

async fn set_statement_timeout(tx: &mut PgConnection) -> sqlx::Result<()> {
    // The server-side timeout is scoped to the projection transaction.
    // ast-grep-ignore: owner-handwritten-query
    sqlx::query("set local statement_timeout = '5s'")
        .execute(tx)
        .await?;
    Ok(())
}

async fn publish(
    pool: &PgPool,
    source: Uuid,
    address: &str,
    readings: Vec<PlaceReading>,
) -> sqlx::Result<PlaceBindings> {
    let mut tx = pool.begin().await?;
    set_statement_timeout(&mut tx).await?;
    let current = bindings(&mut *tx, source, address, Some(LockType::Share)).await?;
    upsert_readings(&mut tx, source, address, readings).await?;
    tx.commit().await?;
    Ok(current)
}

/// Expand the typed PostgreSQL recordset and recheck exact bindings under lock in the same write.
/// Revocation must wait for an already dispatched commit, even on the first sample for a role.
async fn upsert_readings(
    tx: &mut PgConnection,
    source: Uuid,
    address: &str,
    readings: Vec<PlaceReading>,
) -> sqlx::Result<()> {
    // ast-grep-ignore: owner-handwritten-query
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
    .execute(tx)
    .await?;
    Ok(())
}

async fn reset(pool: &PgPool, source: Uuid, address: &str) -> sqlx::Result<PlaceBindings> {
    let mut tx = pool.begin().await?;
    set_statement_timeout(&mut tx).await?;
    let current = bindings(&mut *tx, source, address, Some(LockType::NoKeyUpdate)).await?;
    let (sql, args) = Statement::update()
        .table(OBSERVATIONS)
        .value("value", None::<f64>)
        .value("unit", None::<&str>)
        .value("observed_at", Func::cust("clock_timestamp"))
        .and_where(Expr::col("source_id").eq(source))
        .and_where(Expr::col("value").is_not_null())
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(current)
}

async fn forget(pool: &PgPool, source: Uuid) -> sqlx::Result<()> {
    let mut tx = pool.begin().await?;
    set_statement_timeout(&mut tx).await?;
    // A cancelled publisher may already be committing a row not yet visible.
    // Wait for its binding locks before deleting the source's projection.
    let (sql, args) = Statement::select()
        .expr(Expr::cust("1"))
        .from(BINDINGS)
        .and_where(Expr::col("source_id").eq(source))
        .lock(LockType::NoKeyUpdate)
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut *tx)
        .await?;
    let (sql, args) = Statement::delete()
        .from_table(OBSERVATIONS)
        .and_where(Expr::col("source_id").eq(source))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut *tx)
        .await?;
    tx.commit().await
}
