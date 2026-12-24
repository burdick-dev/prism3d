//! Machines owner ports for Filament. These reads never dispatch a device
//! command or mutate inventory.

mod feed;
mod occupancy;
mod placement;
mod positions;

use std::{future::Future, pin::Pin};

use prism3d_contracts::machines::JobId;
use prism3d_contracts::machines::materials_v1::{
    ChangePage, CurrentMachine, Cursor, FilamentMaterialsGrant, History, JobSummary,
    MachinesMaterialsAccess, MaterialsReader, ReadError,
};
use prism3d_contracts::recovery_v1::RecoveryWindow;
use sea_query::{Expr, ExprTrait, PostgresQueryBuilder, Query};
use sea_query_sqlx::SqlxBinder;
use sqlx::{AssertSqlSafe, PgPool};
use uuid::Uuid;

use crate::postgres::{read_snapshot, uuid};

pub(super) use feed::{Fact, Location, Presence, append, lock_stream};
pub(super) use occupancy::{
    accepted_stamps, has_ambiguous_positions, publish_occupancy, record_occupancy,
    suppress_ambiguity,
};
pub use placement::PlacementPort;
pub(super) use positions::slot_rows;

/// Retire material evidence before a configured machine is removed or pointed
/// at another device. Retired reports do not unload inventory or prove drying
/// completion.
pub(super) async fn retire(db: &mut sqlx::PgConnection, machine: Uuid) -> sqlx::Result<()> {
    lock_stream(db).await?;
    let before = slot_rows(db, Some(machine)).await?;
    let (sql, args) = Query::update()
        .table("printer_positions")
        .value("attached", false)
        .and_where(Expr::col("printer_id").eq(machine))
        .and_where(Expr::col("attached"))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut *db)
        .await?;
    let after = slot_rows(db, Some(machine)).await?;
    publish_occupancy(db, &before, after, chrono::Utc::now()).await?;
    super::drying::retire(db, machine).await
}

/// A read-only adapter for the registered Filament material grant.
pub struct MaterialsPort {
    pool: PgPool,
    access: MachinesMaterialsAccess,
}

impl MaterialsPort {
    pub fn new(pool: PgPool, access: MachinesMaterialsAccess) -> Self {
        Self { pool, access }
    }

    /// Apply the release's explicit age and position retention bounds, deleting
    /// one eligible contiguous prefix. This is maintenance, never a subscriber
    /// read or a condition for writing local device evidence.
    pub async fn maintain_history(&self, window: RecoveryWindow) -> sqlx::Result<()> {
        feed::maintain(&self.pool, window).await
    }

    /// The restore coordinator must rotate the generation before resuming a
    /// restored database on a divergent timeline, with owners quiesced.
    pub async fn fence_restored_history(&self, restored: History) -> Result<History, ReadError> {
        let (sql, args) = Query::update()
            .table(feed::STREAM)
            .value("generation", uuid())
            .and_where(Expr::col("source").eq(Uuid::from(restored.source)))
            .and_where(Expr::col("generation").eq(Uuid::from(restored.generation)))
            .returning_col("generation")
            .build_sqlx(PostgresQueryBuilder);
        let generation: Uuid = sqlx::query_scalar_with(AssertSqlSafe(sql), args)
            .fetch_optional(&self.pool)
            .await
            .map_err(unavailable)?
            .ok_or(ReadError::DifferentHistory)?;
        Ok(History {
            source: restored.source,
            generation: generation.into(),
        })
    }
}

type Read<'a, T> = Pin<Box<dyn Future<Output = Result<T, ReadError>> + Send + 'a>>;

impl MaterialsReader for MaterialsPort {
    fn current<'a>(&'a self, grant: &'a FilamentMaterialsGrant) -> Read<'a, Vec<CurrentMachine>> {
        Box::pin(async move {
            self.access.authorize(grant)?;
            positions::current(&self.pool).await.map_err(unavailable)
        })
    }

    fn job_summary<'a>(
        &'a self,
        grant: &'a FilamentMaterialsGrant,
        job: JobId,
    ) -> Read<'a, Option<JobSummary>> {
        Box::pin(async move {
            self.access.authorize(grant)?;
            super::job_records::material_job_summary(&self.pool, job)
                .await
                .map_err(unavailable)
        })
    }

    fn read_changes<'a>(
        &'a self,
        grant: &'a FilamentMaterialsGrant,
        after: Option<Cursor>,
    ) -> Read<'a, ChangePage> {
        Box::pin(async move {
            self.access.authorize(grant)?;
            feed::read(&self.pool, after).await
        })
    }
}

fn unavailable(error: sqlx::Error) -> ReadError {
    tracing::warn!(%error, "Machines material read failed");
    ReadError::Unavailable
}
