//! SQLx validates each product's history against its own migration set (ADR 0022).

use sqlx::migrate::{MigrateError, Migration, MigrationType, Migrator};
use sqlx::{PgPool, SqlSafeStr};

/// This service's migration history. `prism3d` records its own in `_sqlx_migrations`.
pub const MIGRATION_HISTORY: &str = "_filament_migrations";

const FILAMENT: Migrator = sqlx::migrate!();
static BUNDLED: Migrator = sqlx::migrate!("./migrations/bundled");
static STANDALONE: Migrator = sqlx::migrate!("./migrations/standalone");
static APP: Migrator = sqlx::migrate!("./migrations/home-assistant");

/// Initialize or upgrade the bundle's dedicated inventory database.
pub async fn migrate(pool: &PgPool) -> Result<(), MigrateError> {
    let mut connection = pool.acquire().await?;
    connection.close_on_drop();
    bundled_migrator().run(&mut *connection).await
}

/// The same inventory migration plan used at startup, for upgrade fixtures.
#[doc(hidden)]
pub fn bundled_migrator() -> Migrator {
    let baseline = baseline(
        "Bundled Filament inventory",
        concat!(
            include_str!("../migrations/standalone/0000_filament_tables.sql"),
            "\n",
            include_str!("../migrations/bundled/source.sql.inc"),
        ),
    );
    build(
        std::iter::once(baseline).chain(BUNDLED.iter().cloned()),
        None,
    )
}

/// Initializes or upgrades a standalone Filament database with local sign-in.
pub async fn migrate_standalone(pool: &PgPool) -> Result<(), MigrateError> {
    run_local(pool, STANDALONE.iter().cloned()).await
}

/// Initializes or upgrades a dedicated Home Assistant App database.
pub async fn migrate_home_assistant(pool: &PgPool) -> Result<(), MigrateError> {
    // Bind the host to the first transaction. Even before 0033, a local
    // database has a different 0000 checksum and cannot become an App.
    let baseline = baseline(
        "Home Assistant inventory and profiles",
        concat!(
            include_str!("../migrations/standalone/0000_filament_tables.sql"),
            "\n",
            include_str!("../migrations/home-assistant/profiles.sql.inc"),
        ),
    );
    // Share the AI tables, never local sign-in or the local Home Assistant connection.
    let ai = STANDALONE.iter().filter(|m| m.version == 34).cloned();
    let host = std::iter::once(baseline)
        .chain(ai)
        .chain(APP.iter().cloned());
    run_local(pool, host).await
}

fn baseline(description: &'static str, sql: &'static str) -> Migration {
    Migration::new(
        0,
        description.into(),
        MigrationType::Simple,
        sql.into_sql_str(),
        false,
    )
}

async fn run_local(
    pool: &PgPool,
    host: impl Iterator<Item = Migration>,
) -> Result<(), MigrateError> {
    // SQLx's advisory lock belongs to the session. Don't return it to the pool on failure.
    let mut connection = pool.acquire().await?;
    connection.close_on_drop();
    let legacy_view = legacy_view_applied(&mut connection).await?.then(|| {
        Migration::new(
            32,
            "Filament places".into(),
            MigrationType::Simple,
            include_str!("../migration-history/0032_filament_places.sql").into_sql_str(),
            false,
        )
    });
    build(host, legacy_view).run(&mut *connection).await
}

fn build(host: impl Iterator<Item = Migration>, legacy_view: Option<Migration>) -> Migrator {
    let mut migrator = Migrator::with_migrations(
        host.chain(FILAMENT.iter().cloned())
            .chain(legacy_view)
            .collect(),
    );
    migrator.dangerous_set_table_name(MIGRATION_HISTORY);
    migrator
}

/// Keep the checksum of an already-applied standalone view migration in scope
/// for SQLx validation without running its SQL on a fresh installation.
async fn legacy_view_applied(connection: &mut sqlx::PgConnection) -> sqlx::Result<bool> {
    let exists =
        sqlx::query_scalar::<_, bool>("select to_regclass('_filament_migrations') is not null")
            .fetch_one(&mut *connection)
            .await?;
    if !exists {
        return Ok(false);
    }
    sqlx::query_scalar("select exists (select from _filament_migrations where version = 32)")
        .fetch_one(connection)
        .await
}
