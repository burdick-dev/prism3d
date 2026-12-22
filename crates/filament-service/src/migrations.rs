//! SQLx validates each product's history against its own migration set (ADR 0022).

use sqlx::migrate::{MigrateError, Migration, MigrationType, Migrator};
use sqlx::{PgPool, SqlSafeStr};

/// This service's migration history. `prism3d` records its own in `_sqlx_migrations`.
pub const MIGRATION_HISTORY: &str = "_filament_migrations";

const FILAMENT: Migrator = sqlx::migrate!();
static STANDALONE: Migrator = sqlx::migrate!("./migrations/standalone");
static APP: Migrator = sqlx::migrate!("./migrations/home-assistant");

/// Applies pending migrations in the shared workshop. A failure here must stop startup.
pub async fn migrate(pool: &PgPool) -> Result<(), MigrateError> {
    run(pool, FILAMENT).await
}

/// Initializes or upgrades a standalone Filament database with local sign-in.
pub async fn migrate_standalone(pool: &PgPool) -> Result<(), MigrateError> {
    run(pool, standalone(STANDALONE.iter().cloned())).await
}

/// Initializes or upgrades a dedicated Home Assistant App database.
pub async fn migrate_home_assistant(pool: &PgPool) -> Result<(), MigrateError> {
    // Bind the host to the first transaction. Even before 0033, a local
    // database has a different 0000 checksum and cannot become an App.
    let baseline = Migration::new(
        0,
        "Home Assistant inventory and profiles".into(),
        MigrationType::Simple,
        concat!(
            include_str!("../migrations/standalone/0000_filament_tables.sql"),
            "\n",
            include_str!("../migrations/home-assistant/profiles.sql.inc"),
        )
        .into_sql_str(),
        false,
    );
    // Share the AI tables, never local sign-in or the local Home Assistant connection.
    let ai = STANDALONE.iter().filter(|m| m.version == 34).cloned();
    let host = std::iter::once(baseline)
        .chain(ai)
        .chain(APP.iter().cloned());
    run(pool, standalone(host)).await
}

fn standalone(host: impl Iterator<Item = Migration>) -> Migrator {
    // 0012 only repairs old AMS records, including a reference in the workshop's printers table.
    let migrations = host
        .chain(FILAMENT.iter().filter(|m| m.version != 12).cloned())
        .collect();
    Migrator::with_migrations(migrations)
}

async fn run(pool: &PgPool, mut migrator: Migrator) -> Result<(), MigrateError> {
    migrator.dangerous_set_table_name(MIGRATION_HISTORY);
    // SQLx's advisory lock belongs to the session. Don't return it to the pool on failure.
    let mut connection = pool.acquire().await?;
    connection.close_on_drop();
    migrator.run(&mut *connection).await
}
