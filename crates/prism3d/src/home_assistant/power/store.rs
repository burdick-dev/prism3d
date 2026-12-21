//! Store printer power assignments, guarded by the printer and the validated HA address.

use std::collections::HashMap;
use std::time::Duration;

use sqlx::{PgConnection, PgPool, Postgres, Transaction};
use tokio::time::timeout;
use uuid::Uuid;

use super::Binding;
use crate::home_assistant::store::{SavedConnection, is_power_source_violation};

const SAVE_WAIT: Duration = Duration::from_secs(10);

pub(super) async fn list(
    pool: &PgPool,
    connection_url: Option<&str>,
) -> sqlx::Result<Vec<Binding>> {
    sqlx::query_as(
        "select printer_id, revision, device_id, device_name, plug_state, power, energy
         from printer_power_bindings
         where $1::text is null or connection_url = $1
         order by printer_id",
    )
    .bind(connection_url)
    .fetch_all(pool)
    .await
}

pub(super) async fn revisions(
    pool: &PgPool,
    connection_url: &str,
) -> sqlx::Result<HashMap<Uuid, Uuid>> {
    let rows = sqlx::query_as(
        "select printer_id, revision from printer_power_bindings where connection_url = $1",
    )
    .bind(connection_url)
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
    connection_url: &str,
) -> sqlx::Result<Option<SwitchBinding>> {
    sqlx::query_as(
        "select device_id, plug_state
         from printer_power_bindings
         where printer_id = $1 and revision = $2 and connection_url = $3",
    )
    .bind(printer_id)
    .bind(revision)
    .bind(connection_url)
    .fetch_optional(pool)
    .await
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

/// Serialize checks and writes that can add an owner, before taking any row locks. The URL is
/// the canonical saved HA URL. Removing an owner can't make the switch shared, and changes to
/// the binding being acted on are separately excluded by its revision and row lock.
pub(super) async fn lock_outlet(
    tx: &mut PgConnection,
    connection_url: &str,
    entity_id: &str,
) -> sqlx::Result<()> {
    sqlx::query(
        "select pg_advisory_xact_lock(hashtextextended(
            'prism3d:printer-power:' || jsonb_build_array($1::text, $2::text)::text, 0
        ))",
    )
    .bind(connection_url)
    .bind(entity_id)
    .execute(tx)
    .await
    .map(drop)
}

pub(super) async fn has_other_owner(
    tx: &mut PgConnection,
    connection_url: &str,
    entity_id: &str,
    printer_id: Uuid,
) -> sqlx::Result<bool> {
    sqlx::query_scalar(
        "select exists (
            select 1 from printer_power_bindings
            where connection_url = $1 and plug_state = $2 and printer_id <> $3
        )",
    )
    .bind(connection_url)
    .bind(entity_id)
    .bind(printer_id)
    .fetch_one(tx)
    .await
}

/// Keep the verified binding and HA connection in place until the service call is acknowledged.
pub(super) async fn lock_binding(
    tx: &mut PgConnection,
    printer_id: Uuid,
    revision: Uuid,
    saved: &SavedConnection,
) -> sqlx::Result<bool> {
    sqlx::query_scalar::<_, bool>(
        "select true
         from printer_power_bindings b
         join home_assistant_connection c on c.url = b.connection_url
         where b.printer_id = $1 and b.revision = $2
           and c.url = $3 and c.source_id = $4 and c.access_token = $5
         for update of b for share of c",
    )
    .bind(printer_id)
    .bind(revision)
    .bind(&saved.credentials.url)
    .bind(saved.source_id)
    .bind(&saved.credentials.access_token)
    .fetch_optional(tx)
    .await
    .map(|found| found.is_some())
}

pub(super) enum SaveError {
    PrinterMissing,
    ConnectionChanged,
    DeviceConflict,
    BindingChanged,
    Database(sqlx::Error),
}

pub(super) async fn save(
    mut tx: sqlx::PgTransaction<'_>,
    connection_url: &str,
    binding: &Binding,
    expected_revision: Option<Uuid>,
) -> Result<(), SaveError> {
    // An edit may update an existing revision, but must never recreate a removed binding.
    let statement = if expected_revision.is_some() {
        "update printer_power_bindings
         set device_name = $4, plug_state = $5, power = $6, energy = $7, revision = $8
         where printer_id = $1 and connection_url = $2 and device_id = $3 and revision = $9"
    } else {
        "insert into printer_power_bindings as current
         (printer_id, connection_url, device_id, device_name, plug_state, power, energy, revision)
         values ($1, $2, $3, $4, $5, $6, $7, $8)
         on conflict (printer_id) do update
         set device_name = excluded.device_name, plug_state = excluded.plug_state,
             power = excluded.power, energy = excluded.energy, revision = excluded.revision
         where current.connection_url = excluded.connection_url and current.device_id = excluded.device_id"
    };
    let mut query = sqlx::query(statement)
        .bind(binding.printer_id)
        .bind(connection_url)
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
        limit_wait(&mut tx).await.map_err(SaveError::Database)?;
        if let Some(entity_id) = &binding.entities.plug_state {
            lock_outlet(&mut tx, connection_url, entity_id)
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
        tx.commit().await.map_err(SaveError::Database)
    })
    .await
    .map_err(|elapsed| SaveError::Database(sqlx::Error::Io(elapsed.into())))?
}

fn classify_save_error(error: sqlx::Error) -> SaveError {
    if is_power_source_violation(&error) {
        SaveError::ConnectionChanged
    } else if error.as_database_error().and_then(|db| db.constraint())
        == Some("printer_power_bindings_printer_fk")
    {
        SaveError::PrinterMissing
    } else {
        SaveError::Database(error)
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
