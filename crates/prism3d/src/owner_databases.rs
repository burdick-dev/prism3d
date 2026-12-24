//! Migrate exactly the owners installed in the Workshop process.

use std::env;

use prism3d_host::{HostDatabaseConfig, HostPool};
use sqlx::PgPool;

use super::{RunError, filament_mount, production_mount};

pub(super) struct Installed {
    pub host: HostPool,
    pub machines: PgPool,
    pub filament: Option<filament_mount::Inventory>,
    pub production: Option<production_mount::Installed>,
}

/// One-shot bootstrap uses the same owner migration paths as normal startup.
/// It does not check the keys, write setup state, or start any app.
pub(super) async fn migrate() -> Result<(), RunError> {
    let database = HostDatabaseConfig::from_env().map_err(super::host_diagnostic)?;
    prepare(&database).await?;
    Ok(())
}

pub(super) async fn prepare(database: &HostDatabaseConfig) -> Result<Installed, RunError> {
    let machines_url = required("PRISM3D_MACHINES_DATABASE_URL")?;
    let queue_config = production_mount::Config::from_lookup(|name| env::var(name).ok())?;
    let inventory = filament_mount::InventoryConfig::read(database).await?;
    let host = open_host(database).await?;
    let machines = open_machines(&machines_url).await?;
    let filament = match inventory {
        Some(config) => Some(config.prepare().await?),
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

async fn open_host(database: &HostDatabaseConfig) -> Result<HostPool, String> {
    let pool = database
        .connect()
        .await
        .map_err(|error| format!("Host database connection failed: {error}"))?;
    prism3d_host::migrate(&pool)
        .await
        .map_err(|error| format!("Host database migration failed: {error}"))?;
    Ok(pool)
}

async fn open_machines(url: &str) -> Result<PgPool, String> {
    let pool = PgPool::connect(url)
        .await
        .map_err(|error| format!("Machines database connection failed: {error}"))?;
    printer_service::migrate(&pool)
        .await
        .map_err(|error| format!("Machines database migration failed: {error}"))?;
    Ok(pool)
}
