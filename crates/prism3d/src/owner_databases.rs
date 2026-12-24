//! Migrate exactly the owners installed in the Workshop process.

use std::env;

use sqlx::PgPool;
use sqlx::migrate::MigrateError;

use super::{RunError, filament_mount, production_mount};

pub(super) struct Installed {
    pub host: PgPool,
    pub machines: PgPool,
    pub filament: Option<filament_mount::Inventory>,
    pub production: Option<production_mount::Installed>,
}

/// One-shot bootstrap uses the same owner migration paths as normal startup.
/// It does not check the keys, write setup state, or start any app.
pub(super) async fn migrate() -> Result<(), RunError> {
    let host_url = required("DATABASE_URL")?;
    prepare(&host_url).await?;
    Ok(())
}

pub(super) async fn prepare(host_url: &str) -> Result<Installed, RunError> {
    let machines_url = required("PRISM3D_MACHINES_DATABASE_URL")?;
    let queue_config = production_mount::Config::from_lookup(|name| env::var(name).ok())?;
    let host = open("Host", host_url, prism3d_host::migrate).await?;
    let machines = open("Machines", &machines_url, printer_service::migrate).await?;
    let filament = match filament_mount::database_url() {
        Some(url) => Some(filament_mount::Inventory::prepare(url).await?),
        None => None,
    };
    let production = match queue_config {
        Some(config) => Some(config.prepare().await?),
        None => None,
    };
    Ok(Installed {
        host,
        machines,
        filament,
        production,
    })
}

fn required(name: &str) -> Result<String, String> {
    env::var(name)
        .ok()
        .filter(|url| !url.trim().is_empty())
        .ok_or_else(|| format!("{name} is required"))
}

async fn open(
    owner: &str,
    url: &str,
    migrate: impl AsyncFnOnce(&PgPool) -> Result<(), MigrateError>,
) -> Result<PgPool, String> {
    let pool = PgPool::connect(url)
        .await
        .map_err(|error| format!("{owner} database connection failed: {error}"))?;
    migrate(&pool)
        .await
        .map_err(|error| format!("{owner} database migration failed: {error}"))?;
    Ok(pool)
}
