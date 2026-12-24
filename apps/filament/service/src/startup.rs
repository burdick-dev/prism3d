//! Standalone and bundled products initialize one inventory owner.

use std::{
    net::SocketAddr,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use axum::Router;
use prism3d_contracts::host::{
    configuration_v1::bind_source_configuration,
    source_bindings_v1::{SourceBindingsGrant, bind_source_bindings},
};
use prism3d_host::{
    HomeAssistantMonitor, Host, HostDatabaseConfig, HostPool, LocalIdentity, StartupError,
    source_configuration::HostSourceConfiguration,
};
use prism3d_identity::{Provider, cookie::SessionKey, public_origin};
use tokio::net::TcpListener;
use tokio::sync::watch;

use crate::{
    Admission, AppState, LocalConfig, Mode, Sources, StartError, app, automatic, catalog, changes,
    database::Pool, details, host_database::prepare_host, ingress, machines::Machines,
    place_climate::Sensors, standalone, tailscale,
};

/// Catalog from the selected release image, with its manifest and licenses.
pub const DEFAULT_CATALOG: &str = "/usr/share/filament/catalog";

/// Where the image puts the Filament web app build.
pub const DEFAULT_WEB_ROOT: &str = "/usr/share/filament/web";

/// SQLite owner database, relative to the service's working directory by default.
pub const DEFAULT_SQLITE_PATH: &str = "filament.sqlite3";

/// Where Tailscale's API is unless `TAILSCALE_API_URL` says otherwise (ADR 0025).
pub use tailscale::api::DEFAULT_API as DEFAULT_TAILSCALE_API;

#[derive(Debug, PartialEq, Eq)]
pub struct Settings {
    pub mode: Mode,
    pub database_url: String,
    pub sqlite_path: PathBuf,
    pub public_url: String,
    pub bind: SocketAddr,
    pub catalog: PathBuf,
    pub web_root: PathBuf,
    pub tailscale_api: String,
}

impl Settings {
    /// Read deployment settings. `lookup` is typically `std::env::var`.
    pub fn from_lookup(lookup: impl Fn(&str) -> Option<String>) -> Result<Self, String> {
        let database_url = lookup("PRISM3D_FILAMENT_DATABASE_URL")
            .filter(|url| !url.is_empty())
            .unwrap_or_default();
        let sqlite_path = lookup("PRISM3D_FILAMENT_SQLITE_PATH")
            .map_or_else(|| DEFAULT_SQLITE_PATH.into(), Into::into);
        let public_url = lookup("PRISM3D_PUBLIC_URL")
            .and_then(|url| public_origin(&url))
            .ok_or("PRISM3D_PUBLIC_URL must be an https origin, or http on localhost")?;
        let mode = Mode::parse(lookup("FILAMENT_MODE").as_deref())?;
        let bind = match lookup("FILAMENT_BIND") {
            Some(value) => value
                .parse()
                .map_err(|_not_an_address| "FILAMENT_BIND must be an ip:port address")?,
            None if mode == Mode::Standalone => SocketAddr::from(([127, 0, 0, 1], 8080)),
            None if mode == Mode::HomeAssistant => SocketAddr::from(([0, 0, 0, 0], 8099)),
            None => SocketAddr::from(([0, 0, 0, 0], 8080)),
        };
        Ok(Self {
            mode,
            database_url,
            sqlite_path,
            public_url,
            bind,
            catalog: lookup("FILAMENT_CATALOG").map_or_else(|| DEFAULT_CATALOG.into(), Into::into),
            web_root: lookup("FILAMENT_WEB_ROOT")
                .map_or_else(|| DEFAULT_WEB_ROOT.into(), Into::into),
            tailscale_api: lookup("TAILSCALE_API_URL")
                .unwrap_or_else(|| DEFAULT_TAILSCALE_API.into()),
        })
    }

    pub async fn open_database(&self) -> Result<Pool, StartError> {
        open_database(&self.database_url, &self.sqlite_path).await
    }
}

/// Open and migrate Filament without initializing Host or starting a listener.
pub async fn open_database(postgres_url: &str, sqlite_path: &Path) -> Result<Pool, StartError> {
    let pool = Pool::connect(
        (!postgres_url.is_empty()).then_some(postgres_url),
        sqlite_path,
    )
    .await
    .map_err(StartError::Database)?;
    pool.migrate().await.map_err(StartError::Migration)?;
    tracing::info!(engine = ?pool.engine(), "Filament owner database ready");
    Ok(pool)
}

pub struct BundlePorts {
    pub host: Host,
    pub identity: Arc<LocalIdentity>,
    pub sources: Sources,
    pub machines: Option<Arc<Machines>>,
    pub material_wakes: watch::Receiver<()>,
    /// The document selected by the release profile, within Filament's web root.
    pub document: &'static str,
}

/// Mount Filament in the workshop release. No listener or Host is created here.
pub async fn mount(
    settings: &Settings,
    pool: impl Into<Pool>,
    ports: BundlePorts,
) -> Result<(Router, crate::Changes), StartError> {
    let catalog = catalog::load(&settings.catalog)?;
    let mut state =
        start_workers(settings, pool.into(), catalog, Some(ports.identity.clone())).await?;
    state.machines = ports.machines.clone();
    tokio::spawn(automatic::watch(state.pool.clone(), ports.sources.clone()));
    if let Some(machines) = ports.machines {
        tokio::spawn(catch_up(state.pool.clone(), machines, ports.material_wakes));
    }
    let changes = state.changes.clone();
    let router = app(
        state,
        &settings.web_root,
        Admission::Bundled(ports.host, ports.identity, ports.document),
        ports.sources,
    );
    Ok((router, changes))
}

async fn catch_up(pool: Pool, machines: Arc<Machines>, mut wakes: watch::Receiver<()>) {
    let mut poll = tokio::time::interval(Duration::from_secs(2));
    poll.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            _ = poll.tick() => {},
            wake = wakes.changed() => {
                if wake.is_err() {
                    // The release's producer stopped; keep checking the authoritative store.
                    poll.tick().await;
                }
            }
        }
        if let Err(error) = machines.catch_up(&pool).await {
            tracing::warn!(%error, "Filament could not catch up to the Machines material history");
        }
    }
}

/// Exercise the private app routes with test-issued identity headers. The
/// deployed binary never chooses this entry point.
#[doc(hidden)]
pub async fn start(settings: &Settings) -> Result<(TcpListener, Router), StartError> {
    match settings.mode {
        Mode::Standalone => {
            return Err("standalone Filament requires local sign-in configuration".into());
        }
        Mode::HomeAssistant => {
            return Err("the Home Assistant App requires Supervisor ingress".into());
        }
        Mode::Bundled => {}
    }
    let (listener, state) = prepare(settings).await?;
    Ok((
        listener,
        app(
            state,
            &settings.web_root,
            Admission::Fixture,
            Sources::disconnected(),
        ),
    ))
}

/// A private route fixture with the same owner contracts as the release.
#[doc(hidden)]
pub async fn start_fixture_with_machines(
    settings: &Settings,
    machines: Option<Arc<Machines>>,
    sources: Sources,
    material_wakes: watch::Receiver<()>,
) -> Result<(TcpListener, Router), StartError> {
    let (listener, mut state) = prepare(settings).await?;
    state.machines = machines.clone();
    tokio::spawn(automatic::watch(state.pool.clone(), sources.clone()));
    if let Some(machines) = machines {
        tokio::spawn(catch_up(state.pool.clone(), machines, material_wakes));
    }
    Ok((
        listener,
        app(state, &settings.web_root, Admission::Fixture, sources),
    ))
}

/// Start a local Host on a fixture PostgreSQL database without a settings key.
#[doc(hidden)]
pub async fn start_with_identity(
    settings: &Settings,
    host_database_url: &str,
    key: SessionKey,
    providers: Vec<Provider>,
) -> Result<(TcpListener, Router), StartError> {
    start_standalone(
        settings,
        host_database_url,
        LocalConfig {
            session_key: key,
            providers,
            settings_key: None,
            replace_settings_key: false,
        },
    )
    .await
}

/// Start the standalone router on an explicitly supplied fixture PostgreSQL database.
#[doc(hidden)]
pub async fn start_standalone(
    settings: &Settings,
    host_database_url: &str,
    config: LocalConfig,
) -> Result<(TcpListener, Router), StartError> {
    let database = || {
        HostDatabaseConfig::from_lookup(|name| {
            (name == "DATABASE_URL").then(|| host_database_url.to_owned())
        })
    };
    start_local(settings, database, config).await
}

async fn start_local(
    settings: &Settings,
    database: impl FnOnce() -> Result<HostDatabaseConfig, StartupError>,
    config: LocalConfig,
) -> Result<(TcpListener, Router), StartError> {
    if settings.mode != Mode::Standalone {
        return Err("bundled Filament uses Prism3D sign-in".into());
    }
    let host_pool = prepare_host(settings, &database()?).await?;
    if !prism3d_host::validate_local_database(&host_pool)
        .await
        .map_err(crate::start_error::unread(
            "Cannot verify the local Host database",
        ))?
    {
        return Err(StartError::NotLocalHost);
    }
    let (listener, state) = prepare(settings).await?;
    let (sources, sensors, bindings) = sensor_ports(&host_pool, &state.pool);
    let monitor = HomeAssistantMonitor::start_with_filament(&host_pool, sensors, bindings)
        .await
        .map_err(crate::start_error::unread(
            "Cannot load Home Assistant settings",
        ))?;
    let host = standalone::host(settings, host_pool, config, monitor).await?;
    tokio::spawn(automatic::watch(state.pool.clone(), sources.clone()));
    Ok((
        listener,
        app(
            state,
            &settings.web_root,
            Admission::Standalone(host),
            sources,
        ),
    ))
}

pub(super) fn sensor_ports(
    host: &HostPool,
    inventory: &Pool,
) -> (Sources, Arc<Sensors>, SourceBindingsGrant) {
    let (grant, access) = bind_source_configuration();
    let sources = Sources::from_release(
        Arc::new(HostSourceConfiguration::new(host.clone(), access)),
        grant,
    );
    let (bindings, access) = bind_source_bindings();
    (
        sources,
        Arc::new(Sensors::new(inventory.clone(), access)),
        bindings,
    )
}

pub(super) async fn prepare(settings: &Settings) -> Result<(TcpListener, AppState), StartError> {
    let catalog = catalog::load(&settings.catalog)?;
    let pool = settings.open_database().await?;
    let listener = TcpListener::bind(settings.bind)
        .await
        .map_err(StartError::Bind)?;
    let state = start_workers(settings, pool, catalog, None).await?;
    Ok((listener, state))
}

async fn start_workers(
    settings: &Settings,
    pool: Pool,
    catalog: filament::catalog::Catalog,
    identity: Option<Arc<LocalIdentity>>,
) -> Result<AppState, StartError> {
    let refreshed = details::refresh(&pool, &catalog).await?;
    tracing::info!(refreshed, "spool details refreshed from the catalog");
    let tailscale = tailscale::api::Api::new(&settings.tailscale_api);
    let changes = changes::Changes::default();
    changes::start(&pool, changes.clone())
        .await
        .map_err(StartError::Listening)?;
    if settings.mode != Mode::HomeAssistant {
        tokio::spawn(tailscale::watch(pool.clone(), tailscale.clone()));
    }
    Ok(AppState {
        mode: settings.mode,
        pool,
        catalog: Arc::new(catalog),
        public_url: settings.public_url.as_str().into(),
        changes,
        tailscale,
        machines: None,
        identity,
    })
}

/// Only workbench releases without Machines run the Filament executable.
pub async fn run(lookup: impl Fn(&str) -> Option<String>) -> Result<(), StartError> {
    run_with(&lookup, || HostDatabaseConfig::from_lookup(&lookup)).await
}

/// Serve the standalone or Supervisor release selected by the process environment.
///
/// # Errors
/// Returns a startup diagnostic if configuration, storage, or serving fails.
pub async fn run_from_env() -> Result<(), StartError> {
    run_with(
        |name| std::env::var(name).ok(),
        HostDatabaseConfig::from_env,
    )
    .await
}

async fn run_with(
    lookup: impl Fn(&str) -> Option<String>,
    database: impl FnOnce() -> Result<HostDatabaseConfig, StartupError>,
) -> Result<(), StartError> {
    if Mode::parse(lookup("FILAMENT_MODE").as_deref())? == Mode::Bundled {
        return Err(
            "bundled Filament is served by prism3d; configure PRISM3D_FILAMENT_DATABASE_URL".into(),
        );
    }
    let settings = Settings::from_lookup(&lookup)?;
    let (listener, router) = match settings.mode {
        Mode::Standalone => {
            let config = LocalConfig::read(&lookup)?;
            start_local(&settings, database, config).await?
        }
        Mode::HomeAssistant => return ingress::run(&settings, lookup, database).await,
        Mode::Bundled => return Err("bundled Filament must mount in the workshop".into()),
    };
    serve(listener, router).await
}

pub async fn serve(listener: TcpListener, router: Router) -> Result<(), StartError> {
    axum::serve(
        listener,
        router.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .await
    .map_err(StartError::Serving)
}
