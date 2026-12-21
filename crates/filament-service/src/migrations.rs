//! SQLx validates each product's history against its own migration set (ADR 0022).

use sqlx::PgPool;
use sqlx::migrate::{MigrateError, Migrator};

/// This service's migration history. `prism3d` records its own in `_sqlx_migrations`.
pub const MIGRATION_HISTORY: &str = "_filament_migrations";

const FILAMENT: Migrator = sqlx::migrate!();

/// Applies pending migrations in the shared workshop. A failure here must stop startup.
pub async fn migrate(pool: &PgPool) -> Result<(), MigrateError> {
    run(pool, FILAMENT).await
}

/// Initializes or upgrades a standalone Filament database. This does not start the HTTP service.
pub async fn migrate_standalone(pool: &PgPool) -> Result<(), MigrateError> {
    let baseline = sqlx::migrate!("./migrations/standalone");
    // 0012 only repairs old AMS records, including a reference in the workshop's printers table.
    let migrations = baseline
        .iter()
        .chain(FILAMENT.iter().filter(|migration| migration.version != 12))
        .cloned()
        .collect();
    run(pool, Migrator::with_migrations(migrations)).await
}

async fn run(pool: &PgPool, mut migrator: Migrator) -> Result<(), MigrateError> {
    migrator.dangerous_set_table_name(MIGRATION_HISTORY);
    // SQLx's advisory lock belongs to the session. Don't return it to the pool on failure.
    let mut connection = pool.acquire().await?;
    connection.close_on_drop();
    migrator.run(&mut *connection).await
}
