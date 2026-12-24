//! In-process owner interfaces. These adapters never open the Machines database.

use std::sync::Arc;

use filament::catalog::Catalog;
use prism3d_contracts::{filament::stock_v1::StockMatchAccess, host::identity_v1::Identity};
use sea_query::{Func, PostgresQueryBuilder, Query};
use sea_query_sqlx::SqlxBinder;
use sqlx::{AssertSqlSafe, PgPool};
use uuid::Uuid;

use crate::machines::Machines;

mod drying;
mod ledger;
mod stock;
mod stock_errors;

/// The existing Filament owner ports, composed with Host authority and optional Machines.
pub struct Owner {
    pool: PgPool,
    catalog: Arc<Catalog>,
    identity: Arc<dyn Identity>,
    machines: Option<Arc<Machines>>,
    stock_access: Option<StockMatchAccess>,
}

impl Owner {
    /// `machines` may be omitted in standalone Filament. `stock_access` is only
    /// needed when the release installs the optional Production match port.
    pub fn new(
        pool: PgPool,
        catalog: Arc<Catalog>,
        identity: Arc<dyn Identity>,
        machines: Option<Arc<Machines>>,
        stock_access: Option<StockMatchAccess>,
    ) -> Self {
        Self {
            pool,
            catalog,
            identity,
            machines,
            stock_access,
        }
    }
}

/// Snapshot watermark for inventory consumers. A different source/generation or a
/// backwards revision always requires a full reread, even if the tail once matched.
#[derive(Debug, Clone, Copy, PartialEq, Eq, sqlx::FromRow)]
pub struct InventoryRevision {
    source: Uuid,
    generation: Uuid,
    revision: i64,
}

/// Coalesced changes carry no stock facts. Consumers re-read their current
/// admitted slot/inventory views, not a SQL table or a physical command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InventoryChange {
    Unchanged(InventoryRevision),
    Changed(InventoryRevision),
    Reset(InventoryRevision),
}

#[derive(Clone)]
pub struct ChangesReader(PgPool);

impl ChangesReader {
    pub fn new(pool: PgPool) -> Self {
        Self(pool)
    }

    /// Read the watermark from the committed Filament state.
    ///
    /// # Errors
    /// An unavailable owner cannot establish a watermark.
    pub async fn current(&self) -> Result<InventoryRevision, sqlx::Error> {
        let (sql, args) = Query::select()
            .columns(["source", "generation", "revision"])
            .from("filament_inventory_history")
            .build_sqlx(PostgresQueryBuilder);
        sqlx::query_as_with(AssertSqlSafe(sql), args)
            .fetch_one(&self.0)
            .await
    }

    /// Recover after startup, missed notices, lag, or an externally identified restore.
    ///
    /// # Errors
    /// A read failure leaves a consumer's previous revision unchanged.
    pub async fn changes_since(
        &self,
        previous: Option<InventoryRevision>,
    ) -> Result<InventoryChange, sqlx::Error> {
        let current = self.current().await?;
        Ok(match previous {
            Some(previous) if previous == current => InventoryChange::Unchanged(current),
            Some(previous)
                if previous.source == current.source
                    && previous.generation == current.generation
                    && previous.revision < current.revision =>
            {
                InventoryChange::Changed(current)
            }
            _ => InventoryChange::Reset(current),
        })
    }
}

/// The restore coordinator calls this before cutover when evidence external to the
/// restored database detects divergence. A restart alone must not call it.
/// Receipt replay is fenced until operators reconcile the lost range.
///
/// # Errors
/// The restore cannot be made available if its generation cannot be fenced.
pub async fn fence_divergent_restore(pool: &PgPool) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    crate::print_usage::lock(&mut tx).await?;
    let (sql, args) = Query::update()
        .table("filament_inventory_history")
        .value("generation", Func::cust("gen_random_uuid"))
        .value("receipts_fenced", true)
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut *tx)
        .await?;
    tx.commit().await
}
