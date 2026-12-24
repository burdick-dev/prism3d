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
use sea_query::{
    Expr, ExprTrait, Func, LockType, OnConflict, Order, PostgresQueryBuilder, Query,
    SelectStatement,
};
use sea_query_sqlx::SqlxBinder;
use sqlx::{AssertSqlSafe, PgConnection, PgPool, Postgres, Transaction};
use tokio::time::timeout;
use uuid::Uuid;

use super::Binding;

const SAVE_WAIT: Duration = Duration::from_secs(10);
const PROBE_WAIT: Duration = Duration::from_secs(5);
const BINDINGS: &str = "printer_power_bindings";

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
            let binding = Query::select()
                .expr(1)
                .from(BINDINGS)
                .and_where(Expr::col("source_id").eq(Uuid::from(source)))
                .take();
            let (sql, args) = Query::select()
                .expr(Expr::exists(binding))
                .build_sqlx(PostgresQueryBuilder);
            let query = sqlx::query_scalar_with(AssertSqlSafe(sql), args);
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
    let (sql, args) = Query::select()
        .columns([
            "printer_id",
            "revision",
            "device_id",
            "device_name",
            "plug_state",
            "power",
            "energy",
        ])
        .from(BINDINGS)
        .order_by("printer_id", Order::Asc)
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_all(pool)
        .await
}

pub(super) async fn revisions(
    pool: &PgPool,
    source: SourceId,
) -> sqlx::Result<HashMap<Uuid, Uuid>> {
    let (sql, args) = Query::select()
        .columns(["printer_id", "revision"])
        .from(BINDINGS)
        .and_where(Expr::col("source_id").eq(Uuid::from(source)))
        .build_sqlx(PostgresQueryBuilder);
    let rows = sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_all(pool)
        .await?;
    Ok(rows.into_iter().collect())
}

#[derive(sqlx::FromRow)]
pub(super) struct SwitchBinding {
    pub device_id: String,
    pub plug_state: Option<String>,
}

fn binding_at_revision(printer_id: Uuid, revision: Uuid, source: SourceId) -> SelectStatement {
    Query::select()
        .from(BINDINGS)
        .and_where(Expr::col("printer_id").eq(printer_id))
        .and_where(Expr::col("revision").eq(revision))
        .and_where(Expr::col("source_id").eq(Uuid::from(source)))
        .take()
}

pub(super) async fn switch_at_revision(
    pool: &PgPool,
    printer_id: Uuid,
    revision: Uuid,
    source: SourceId,
) -> sqlx::Result<Option<SwitchBinding>> {
    let (sql, args) = binding_at_revision(printer_id, revision, source)
        .columns(["device_id", "plug_state"])
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_optional(pool)
        .await
}

pub(super) async fn lock_binding(
    tx: &mut PgConnection,
    printer_id: Uuid,
    revision: Uuid,
    source: SourceId,
) -> sqlx::Result<bool> {
    let (sql, args) = binding_at_revision(printer_id, revision, source)
        .expr(Expr::val(true))
        .lock(LockType::Update)
        .build_sqlx(PostgresQueryBuilder);
    let matched: Option<bool> = sqlx::query_scalar_with(AssertSqlSafe(sql), args)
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
    // ast-grep-ignore: owner-handwritten-query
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
    // PostgreSQL's transaction-scoped advisory lock serializes checks even before a row exists.
    let key = Expr::cust_with_exprs(
        "hashtextextended('prism3d:printer-power:' || jsonb_build_array($1::uuid, $2::text)::text, 0)",
        [Expr::val(Uuid::from(source)), Expr::val(entity_id)],
    );
    let (sql, args) = Query::select()
        .expr(Func::cust("pg_advisory_xact_lock").arg(key))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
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
    let other = Query::select()
        .expr(1)
        .from(BINDINGS)
        .and_where(Expr::col("source_id").eq(Uuid::from(source)))
        .and_where(Expr::col("plug_state").eq(entity_id))
        .and_where(Expr::col("printer_id").ne(printer_id))
        .take();
    let (sql, args) = Query::select()
        .expr(Expr::exists(other))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_scalar_with(AssertSqlSafe(sql), args)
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
    let source_id = Uuid::from(source);
    let changes = [
        ("device_name", Expr::val(binding.device_name.as_str())),
        (
            "plug_state",
            Expr::val(binding.entities.plug_state.as_deref()),
        ),
        ("power", Expr::val(binding.entities.power.as_deref())),
        ("energy", Expr::val(binding.entities.energy.as_deref())),
        ("revision", Expr::val(binding.revision)),
    ];
    let (sql, args) = if let Some(revision) = expected_revision {
        Query::update()
            .table(BINDINGS)
            .values(changes)
            .and_where(Expr::col("printer_id").eq(binding.printer_id))
            .and_where(Expr::col("source_id").eq(source_id))
            .and_where(Expr::col("device_id").eq(binding.device_id.as_str()))
            .and_where(Expr::col("revision").eq(revision))
            .build_sqlx(PostgresQueryBuilder)
    } else {
        let fields = changes.each_ref().map(|(column, _)| *column);
        Query::insert()
            .into_table(BINDINGS)
            .columns(
                ["printer_id", "source_id", "device_id"]
                    .into_iter()
                    .chain(fields),
            )
            .values(
                [
                    Expr::val(binding.printer_id),
                    Expr::val(source_id),
                    Expr::val(binding.device_id.as_str()),
                ]
                .into_iter()
                .chain(changes.map(|(_, value)| value)),
            )
            .expect("each power binding column has a value")
            .on_conflict(
                OnConflict::column("printer_id")
                    .update_columns(fields)
                    .action_and_where(
                        Expr::col((BINDINGS, "source_id")).eq(Expr::col(("excluded", "source_id"))),
                    )
                    .action_and_where(
                        Expr::col((BINDINGS, "device_id")).eq(Expr::col(("excluded", "device_id"))),
                    )
                    .to_owned(),
            )
            .build_sqlx(PostgresQueryBuilder)
    };
    let query = sqlx::query_with(AssertSqlSafe(sql), args);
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
    let (sql, args) = Query::delete()
        .from_table(BINDINGS)
        .and_where(Expr::col("printer_id").eq(printer_id))
        .and_where(Expr::col("revision").eq(revision))
        .build_sqlx(PostgresQueryBuilder);
    let removed = sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut *db)
        .await?;
    if removed.rows_affected() > 0 {
        return Ok(true);
    }
    // A no-op is idempotent only if there is no binding left. Never delete after this read.
    let remaining = Query::select()
        .expr(1)
        .from(BINDINGS)
        .and_where(Expr::col("printer_id").eq(printer_id))
        .take();
    let (sql, args) = Query::select()
        .expr(Expr::not_exists(remaining))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_one(db)
        .await
}
