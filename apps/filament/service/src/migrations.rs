//! Filament's inventory schema is identical in every release.

use sqlx::PgPool;
use sqlx::migrate::{MigrateError, Migrator};

static INVENTORY: Migrator = sqlx::migrate!();

/// Apply Filament's migrations to its dedicated inventory database.
///
/// # Errors
/// Returns a SQLx error if the history is incompatible or a migration fails.
pub async fn migrate(pool: &PgPool) -> Result<(), MigrateError> {
    let mut connection = pool.acquire().await?;
    // A failed migration can still hold SQLx's session-level advisory lock.
    connection.close_on_drop();
    INVENTORY.run(&mut *connection).await
}
