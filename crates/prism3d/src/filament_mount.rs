//! Workshop-local composition, not an HTTP or database transport between apps.

use std::{env, num::NonZeroU64, path::PathBuf, sync::Arc, time::Duration};

use axum::Router;
use filament_service::{
    BundlePorts, Changes, Database, Settings,
    inventory::{ChangesReader, InventoryChange},
    machines::Machines,
};
use printer_service::{MaterialsPort, PlacementPort, Runtime, UsageFeed};
use prism3d_contracts::host::{
    configuration_v1::bind_source_configuration, source_bindings_v1::bind_source_bindings,
};
use prism3d_contracts::machines::{
    materials_v1::bind_filament_materials, readiness_v1::bind_filament_placement,
    usage_v1::bind_filament_usage,
};
use prism3d_contracts::recovery_v1::RecoveryWindow;
use prism3d_host::{
    HomeAssistantMonitor, Host, HostDatabaseConfig, LocalIdentity, WorkshopProfile,
    source_configuration::HostSourceConfiguration,
};
use sqlx::PgPool;

use super::RunError;

pub fn proxy_socket(installed: bool) -> Result<Option<PathBuf>, String> {
    match configured("PRISM3D_FILAMENT_PROXY_SOCKET") {
        None => Ok(None),
        Some(path) if installed => Ok(Some(path.into())),
        Some(_) => Err("the Filament proxy socket requires an installed Filament owner".into()),
    }
}

fn configured(key: &str) -> Option<String> {
    env::var(key).ok().filter(|value| !value.trim().is_empty())
}

pub struct Inventory {
    pool: Database,
}

pub(super) struct InventoryConfig {
    postgres_url: Option<String>,
    sqlite_path: PathBuf,
}

impl InventoryConfig {
    pub(super) async fn read(host: &HostDatabaseConfig) -> Result<Option<Self>, String> {
        let url = env::var("PRISM3D_FILAMENT_DATABASE_URL").ok();
        // Existing omission overlays explicitly set an empty URL. An unset
        // setting now installs the default SQLite owner.
        if url.as_deref() == Some("") {
            return Ok(None);
        }
        let path = env::var_os("PRISM3D_FILAMENT_SQLITE_PATH").map_or_else(
            || PathBuf::from(filament_service::DEFAULT_SQLITE_PATH),
            Into::into,
        );
        filament_service::check_host_database(host, url.as_deref(), &path)
            .await
            .map_err(|error| error.to_string())?;
        Ok(Some(Self {
            postgres_url: url,
            sqlite_path: path,
        }))
    }

    pub(super) async fn prepare(self) -> Result<Inventory, String> {
        let pool = filament_service::open_database(
            self.postgres_url.as_deref().unwrap_or_default(),
            &self.sqlite_path,
        )
        .await
        .map_err(|error| format!("Filament {error}"))?;
        Ok(Inventory { pool })
    }
}

pub async fn configure(
    inventory: Option<Inventory>,
    host: &Host,
    machines_pool: &PgPool,
    identity: &Arc<LocalIdentity>,
    printer: &Runtime,
    workshop: WorkshopProfile,
) -> Result<(Router, HomeAssistantMonitor), RunError> {
    let Some(inventory) = inventory else {
        let monitor = HomeAssistantMonitor::start_without_filament(&host.pool)
            .await
            .map_err(|_error| RunError::HomeAssistantSettings)?;
        return Ok((Router::new(), with_power_bindings(monitor, machines_pool)));
    };
    mount(inventory, host, machines_pool, identity, printer, workshop).await
}

async fn mount(
    Inventory { pool }: Inventory,
    host: &Host,
    machines_pool: &PgPool,
    identity: &Arc<LocalIdentity>,
    printer: &Runtime,
    workshop: WorkshopProfile,
) -> Result<(Router, HomeAssistantMonitor), RunError> {
    let settings = Settings::from_lookup(|name| match name {
        "PRISM3D_PUBLIC_URL" => Some(host.public_url.clone()),
        "FILAMENT_MODE" => Some("bundled".into()),
        "FILAMENT_BIND" => None,
        name => env::var(name).ok(),
    })?;
    let (materials, materials_access) = bind_filament_materials();
    let (usage, usage_access) = bind_filament_usage();
    let (placement, placement_access) = bind_filament_placement();
    let materials_port = Arc::new(MaterialsPort::new(machines_pool.clone(), materials_access));
    let usage_port = Arc::new(UsageFeed::new(machines_pool.clone(), usage_access));
    let machines = Machines::new(
        materials_port.clone(),
        materials,
        usage_port.clone(),
        usage,
        Arc::new(PlacementPort::new(
            machines_pool.clone(),
            prism3d::printer_authority(identity.clone()),
            placement_access,
        )),
        placement,
    );
    let (configuration, configuration_access) = bind_source_configuration();
    let sources = filament_service::place_climate::Sources::from_release(
        Arc::new(HostSourceConfiguration::new(
            host.pool.clone(),
            configuration_access,
        )),
        configuration,
    );
    let (bindings, bindings_access) = bind_source_bindings();
    let monitor = HomeAssistantMonitor::start_with_filament(
        &host.pool,
        Arc::new(filament_service::place_climate::Sensors::new(
            pool.clone(),
            bindings_access,
        )),
        bindings,
    )
    .await
    .map_err(|_error| RunError::HomeAssistantSettings)?;
    let (router, filament_changes) = filament_service::mount(
        &settings,
        pool.clone(),
        BundlePorts {
            host: host.clone(),
            identity: identity.clone(),
            sources,
            machines: Some(Arc::new(machines)),
            material_wakes: printer.sessions().material_wakes(),
            document: workshop.document(),
        },
    )
    .await
    .map_err(|error| format!("Filament could not mount: {error}"))?;
    let window = RecoveryWindow::new(
        chrono::TimeDelta::days(30),
        NonZeroU64::MIN.saturating_add(99_999),
    )
    .map_err(|error| error.to_string())?;
    tokio::spawn(maintain_history(materials_port, usage_port, window));
    tokio::spawn(recover_inventory_changes(
        ChangesReader::new(pool),
        printer.clone(),
        filament_changes,
    ));
    Ok((router, with_power_bindings(monitor, machines_pool)))
}

fn with_power_bindings(monitor: HomeAssistantMonitor, machines: &PgPool) -> HomeAssistantMonitor {
    let (grant, access) = bind_source_bindings();
    monitor.with_power_bindings(
        printer_service::power_source_bindings(machines.clone(), access),
        grant,
    )
}

async fn maintain_history(
    materials: Arc<MaterialsPort>,
    usage: Arc<UsageFeed>,
    window: RecoveryWindow,
) {
    let mut poll = tokio::time::interval(Duration::from_secs(5 * 60));
    poll.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        poll.tick().await;
        let (material, usage) = tokio::join!(
            materials.maintain_history(window),
            usage.maintain_history(window)
        );
        for error in [material, usage].into_iter().filter_map(Result::err) {
            tracing::warn!(%error, "Machines replay retention could not advance");
        }
    }
}

/// No commands, replicated inventory, or new durable effects. Invalidate only
/// inventory-backed views, without rereading the printer fleet.
async fn recover_inventory_changes(
    reader: ChangesReader,
    printer: Runtime,
    filament_changes: Changes,
) {
    let mut remembered = None;
    let mut poll = tokio::time::interval(Duration::from_secs(2));
    poll.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        poll.tick().await;
        match reader.changes_since(remembered).await {
            Ok(InventoryChange::Unchanged(_)) => {}
            Ok(InventoryChange::Changed(revision) | InventoryChange::Reset(revision)) => {
                remembered = Some(revision);
                printer.invalidate_filament_view();
                filament_changes.invalidate_printer_slot_reads();
            }
            Err(error) => {
                if remembered.take().is_some() {
                    tracing::warn!(
                        target: "prism3d::filament_mount::reverse_inventory",
                        %error,
                        "Filament inventory revision is unavailable"
                    );
                }
            }
        }
    }
}
