//! Store printer power assignments, keyed by the identity verified by Host.

#[cfg(test)]
mod tests;

use std::{collections::HashMap, future::Future, pin::Pin, sync::Arc, time::Duration};

use prism3d_contracts::host::{
    configuration_v1::SourceId,
    source_bindings_v1::{
        BindingPresence, BindingReadError, SourceBindings, SourceBindingsAccess,
        SourceBindingsGrant,
    },
};
use sqlx::{PgConnection, PgPool, Postgres, Transaction};
use tokio::time::timeout;
use uuid::Uuid;

use super::Binding;

const SAVE_WAIT: Duration = Duration::from_secs(10);
const PROBE_WAIT: Duration = Duration::from_secs(5);

/// Register Machines' read-only dependency check for Host source changes.
#[must_use]
pub fn power_source_bindings(
    pool: PgPool,
    access: SourceBindingsAccess,
) -> Arc<dyn SourceBindings> {
    Arc::new(PowerBindings { pool, access })
}

struct PowerBindings {
    pool: PgPool,
    access: SourceBindingsAccess,
}

impl SourceBindings for PowerBindings {
    fn binding_presence<'a>(
        &'a self,
        grant: &'a SourceBindingsGrant,
        source: SourceId,
    ) -> Pin<Box<dyn Future<Output = Result<BindingPresence, BindingReadError>> + Send + 'a>> {
        Box::pin(async move {
            self.access.authorize(grant)?;
            // Host already holds the source exclusively. No save can be
            // in flight for it; a committed read needs no Machines row lock.
            let query = sqlx::query_scalar(
                "select exists (select 1 from printer_power_bindings where source_id = $1)",
            )
            .bind(Uuid::from(source));
            match timeout(PROBE_WAIT, query.fetch_one(&self.pool)).await {
                Ok(Ok(true)) => Ok(BindingPresence::Bound),
                Ok(Ok(false)) => Ok(BindingPresence::Clear),
                Ok(Err(error)) => {
                    tracing::warn!(%error, "could not check current printer power bindings");
                    Err(BindingReadError::Unavailable)
                }
                Err(elapsed) => {
                    tracing::warn!(%elapsed, "printer power binding check timed out");
                    Err(BindingReadError::Unavailable)
                }
            }
        })
    }
}

pub(super) async fn list(pool: &PgPool) -> sqlx::Result<Vec<Binding>> {
    sqlx::query_as(
        "select printer_id, revision, device_id, device_name, plug_state, power, energy
         from printer_power_bindings
         order by printer_id",
    )
    .fetch_all(pool)
    .await
}

pub(super) async fn revisions(
    pool: &PgPool,
    source: SourceId,
) -> sqlx::Result<HashMap<Uuid, Uuid>> {
    let rows = sqlx::query_as(
        "select printer_id, revision from printer_power_bindings where source_id = $1",
    )
    .bind(Uuid::from(source))
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().collect())
}

#[derive(sqlx::FromRow)]
pub(super) struct SwitchBinding {
    pub device_id: String,
    pub plug_state: Option<String>,
}

pub(super) async fn switch_at_revision(
    pool: &PgPool,
    printer_id: Uuid,
    revision: Uuid,
    source: SourceId,
) -> sqlx::Result<Option<SwitchBinding>> {
    sqlx::query_as(
        "select device_id, plug_state
         from printer_power_bindings
         where printer_id = $1 and revision = $2 and source_id = $3",
    )
    .bind(printer_id)
    .bind(revision)
    .bind(Uuid::from(source))
    .fetch_optional(pool)
    .await
}

pub(super) async fn lock_binding(
    tx: &mut PgConnection,
    printer_id: Uuid,
    revision: Uuid,
    source: SourceId,
) -> sqlx::Result<bool> {
    let matched: Option<bool> = sqlx::query_scalar(
        "select true from printer_power_bindings
         where printer_id = $1 and revision = $2 and source_id = $3 for update",
    )
    .bind(printer_id)
    .bind(revision)
    .bind(Uuid::from(source))
    .fetch_optional(tx)
    .await?;
    Ok(matched.is_some())
}

pub(super) async fn begin_guarded(pool: &PgPool) -> sqlx::Result<Transaction<'static, Postgres>> {
    // Ownership must be read from a new snapshot after acquiring the advisory lock.
    let mut tx = pool
        .begin_with("begin isolation level read committed")
        .await?;
    limit_wait(&mut tx).await?;
    Ok(tx)
}

async fn limit_wait(db: &mut PgConnection) -> sqlx::Result<()> {
    // Cancel blocked statements on the server too: dropping a SQLx future only queues rollback.
    sqlx::query("set local statement_timeout = '8s'")
        .execute(db)
        .await?;
    Ok(())
}

/// Serialize checks and writes that can add an owner before taking any local row locks.
/// Removing an owner can't make the switch shared; changes to the target binding are
/// separately excluded by its revision and row lock.
pub(super) async fn lock_outlet(
    tx: &mut PgConnection,
    source: SourceId,
    entity_id: &str,
) -> sqlx::Result<()> {
    sqlx::query(
        "select pg_advisory_xact_lock(hashtextextended(
            'prism3d:printer-power:' || jsonb_build_array($1::uuid, $2::text)::text, 0
        ))",
    )
    .bind(Uuid::from(source))
    .bind(entity_id)
    .execute(tx)
    .await
    .map(drop)
}

pub(super) async fn has_other_owner(
    tx: &mut PgConnection,
    source: SourceId,
    entity_id: &str,
    printer_id: Uuid,
) -> sqlx::Result<bool> {
    sqlx::query_scalar(
        "select exists (
            select 1 from printer_power_bindings
            where source_id = $1 and plug_state = $2 and printer_id <> $3
        )",
    )
    .bind(Uuid::from(source))
    .bind(entity_id)
    .bind(printer_id)
    .fetch_one(tx)
    .await
}

pub(super) enum SaveError {
    PrinterMissing,
    DeviceConflict,
    BindingChanged,
    Database(sqlx::Error),
}

pub(super) async fn stage(
    pool: &PgPool,
    source: SourceId,
    binding: &Binding,
    expected_revision: Option<Uuid>,
) -> Result<Transaction<'static, Postgres>, SaveError> {
    // An edit may update an existing revision, but must never recreate a removed binding.
    let statement = if expected_revision.is_some() {
        "update printer_power_bindings
         set device_name = $4, plug_state = $5, power = $6, energy = $7, revision = $8
         where printer_id = $1 and source_id = $2 and device_id = $3 and revision = $9"
    } else {
        "insert into printer_power_bindings as current
         (printer_id, source_id, device_id, device_name, plug_state, power, energy, revision)
         values ($1, $2, $3, $4, $5, $6, $7, $8)
         on conflict (printer_id) do update
         set device_name = excluded.device_name, plug_state = excluded.plug_state,
             power = excluded.power, energy = excluded.energy, revision = excluded.revision
         where current.source_id = excluded.source_id and current.device_id = excluded.device_id"
    };
    let mut query = sqlx::query(statement)
        .bind(binding.printer_id)
        .bind(Uuid::from(source))
        .bind(&binding.device_id)
        .bind(&binding.device_name)
        .bind(&binding.entities.plug_state)
        .bind(&binding.entities.power)
        .bind(&binding.entities.energy)
        .bind(binding.revision);
    if let Some(revision) = expected_revision {
        query = query.bind(revision);
    }
    timeout(SAVE_WAIT, async {
        let mut tx = begin_guarded(pool).await.map_err(SaveError::Database)?;
        if let Some(entity_id) = &binding.entities.plug_state {
            lock_outlet(&mut tx, source, entity_id)
                .await
                .map_err(SaveError::Database)?;
        }
        let result = query.execute(&mut *tx).await.map_err(classify_save_error)?;
        if result.rows_affected() == 0 {
            return Err(if expected_revision.is_some() {
                SaveError::BindingChanged
            } else {
                SaveError::DeviceConflict
            });
        }
        Ok(tx)
    })
    .await
    .map_err(|elapsed| SaveError::Database(sqlx::Error::Io(elapsed.into())))?
}

fn classify_save_error(error: sqlx::Error) -> SaveError {
    match error.as_database_error().and_then(|db| db.constraint()) {
        Some("printer_power_bindings_printer_fk") => SaveError::PrinterMissing,
        _ => SaveError::Database(error),
    }
}

/// Returns false when a different revision remains at this printer.
pub(super) async fn detach(
    db: &mut PgConnection,
    printer_id: Uuid,
    revision: Uuid,
) -> sqlx::Result<bool> {
    let removed =
        sqlx::query("delete from printer_power_bindings where printer_id = $1 and revision = $2")
            .bind(printer_id)
            .bind(revision)
            .execute(&mut *db)
            .await?;
    if removed.rows_affected() > 0 {
        return Ok(true);
    }
    // A no-op is idempotent only if there is no binding left. Never delete after this read.
    sqlx::query_scalar(
        "select not exists (select 1 from printer_power_bindings where printer_id = $1)",
    )
    .bind(printer_id)
    .fetch_one(db)
    .await
}
