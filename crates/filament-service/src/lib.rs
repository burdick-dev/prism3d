//! The filament service (ADR 0010, ADR 0015). It owns places, spools, tags and drying entries.
//!
//! It is reached only through the proxy, which asks `prism3d` whether the caller is let in before
//! it forwards anything under `/filament` or `/api/filament/`. This service has no sign-in, session
//! key or identity provider, and does not read the identity tables.

use axum::Router;
use axum::routing::get;
use sqlx::PgPool;

/// This service's migration history. `prism3d` records its own in `_sqlx_migrations`.
pub const MIGRATION_HISTORY: &str = "_filament_migrations";

/// Applies this service's pending migrations. A failure here must stop startup.
pub async fn migrate(pool: &PgPool) -> Result<(), sqlx::migrate::MigrateError> {
    let mut migrator = sqlx::migrate!();
    migrator.dangerous_set_table_name(MIGRATION_HISTORY);
    migrator.run(pool).await
}

pub fn router(pool: PgPool) -> Router {
    Router::new()
        .route("/api/filament/health", get(health))
        .with_state(pool)
}

async fn health() -> &'static str {
    "ok"
}
