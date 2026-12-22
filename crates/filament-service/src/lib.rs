//! The filament service (ADR 0010, ADR 0015). It owns places, spools, tags and drying entries,
//! and answers the filament catalog bundled into the image (ADR 0018). It is the only writer of
//! the spool tables, and never writes to the catalog.
//!
//! A private proxy supplies the client address. In the bundle it asks Prism3D to
//! authenticate the browser. Standalone hosts run that same check locally.
//! Integrations use scoped tokens or the Spoolman address allowlist, not sessions.

mod access;
mod ams_drying;
mod api_clients;
mod api_token;
mod automatic;
mod caller_address;
mod catalog;
mod changes;
mod client_usage;
mod custom;
mod deleting;
mod details;
mod details_edit;
mod displace;
mod drying;
mod edit;
mod failure;
mod finishing;
mod history;
mod holders;
mod import_commit;
mod import_preview;
mod import_store;
mod import_yours;
mod ingress;
mod invoice_review;
mod label_preview;
mod labels;
mod link_suggest;
mod linking;
mod migrations;
mod mode;
mod moving;
pub mod my_spools;
mod network;
mod one_spool;
mod place_climate;
mod place_edit;
mod places;
mod print_usage;
mod printer_moves;
mod printer_places;
mod printer_slot;
mod public_api;
mod purchases;
mod receiving;
mod recent_prints;
mod removal;
mod reported;
mod rfid_tags;
mod spool_name;
mod spoolman;
mod spools;
mod standalone;
mod tag_links;
mod tags;
mod tailscale;
mod to_choose;
mod trusted_proxies;
mod used_up;
mod web;

use std::net::SocketAddr;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;

use axum::Router;
use axum::http::header;
use axum::routing::get;
use filament::catalog::Catalog;
use prism3d_identity::{Provider, cookie::SessionKey, public_origin};
use sqlx::PgPool;
use tokio::net::TcpListener;
use tower_http::set_header::SetResponseHeaderLayer;

pub use failure::Failure;
pub use ingress::{HomeAssistant, start_home_assistant};
pub use migrations::{MIGRATION_HISTORY, migrate, migrate_home_assistant, migrate_standalone};
pub use mode::Mode;
pub use standalone::{LocalConfig, permissions_command};

/// What every request handler shares.
#[derive(Clone)]
pub struct AppState {
    pub mode: Mode,
    pub pool: PgPool,
    pub catalog: Arc<Catalog>,
    /// Prism3D's address as people reach it, such as `https://prism3d.example`, for the links
    /// that labels' QR codes open (ADR 0017).
    pub public_url: Arc<str>,
    /// The change streams open on this process (ADR 0020).
    pub changes: changes::Changes,
    /// Tailscale's API, asked only while Settings keeps a credential (ADR 0025).
    pub tailscale: tailscale::api::Api,
}

/// Where the service listens unless `FILAMENT_BIND` says otherwise. Only the proxy connects.
const DEFAULT_BIND: SocketAddr =
    SocketAddr::new(std::net::IpAddr::V4(std::net::Ipv4Addr::UNSPECIFIED), 8080);

/// The folder the catalog is read from unless `FILAMENT_CATALOG` says otherwise. The image puts
/// `catalog.sqlite` and its `manifest.json` here, with the catalog's credits (ADR 0018).
pub const DEFAULT_CATALOG: &str = "/usr/share/filament/catalog";

/// Where the filament app's build is read from unless `FILAMENT_WEB_ROOT` says otherwise. The
/// image puts it here.
pub const DEFAULT_WEB_ROOT: &str = "/usr/share/filament/web";

/// Where Tailscale's API is unless `TAILSCALE_API_URL` says otherwise (ADR 0025).
pub use tailscale::api::DEFAULT_API as DEFAULT_TAILSCALE_API;

/// Everything the service reads from its environment, checked before anything starts.
#[derive(Debug, PartialEq, Eq)]
pub struct Settings {
    pub mode: Mode,
    pub database_url: String,
    pub public_url: String,
    pub bind: SocketAddr,
    pub catalog: PathBuf,
    pub web_root: PathBuf,
    /// Tailscale's API, `https://api.tailscale.com` unless `TAILSCALE_API_URL` says otherwise.
    pub tailscale_api: String,
}

impl Settings {
    /// Reads `DATABASE_URL`, `PRISM3D_PUBLIC_URL`, `FILAMENT_MODE`, `FILAMENT_BIND`, `FILAMENT_CATALOG`,
    /// `FILAMENT_WEB_ROOT` and `TAILSCALE_API_URL` through `lookup`, which is `std::env::var` in the program.
    pub fn from_lookup(lookup: impl Fn(&str) -> Option<String>) -> Result<Self, String> {
        let database_url = lookup("DATABASE_URL").ok_or("DATABASE_URL is required")?;
        let public_url = lookup("PRISM3D_PUBLIC_URL")
            .and_then(|url| public_origin(&url))
            .ok_or("PRISM3D_PUBLIC_URL must be an https origin, or http on localhost")?;
        let mode = Mode::parse(lookup("FILAMENT_MODE").as_deref())?;
        let bind = match lookup("FILAMENT_BIND") {
            Some(value) => value
                .parse()
                .map_err(|_| "FILAMENT_BIND must be an ip:port address")?,
            None if mode == Mode::Standalone => SocketAddr::from(([127, 0, 0, 1], 8080)),
            None if mode == Mode::HomeAssistant => SocketAddr::from(([0, 0, 0, 0], 8099)),
            None => DEFAULT_BIND,
        };
        let catalog = lookup("FILAMENT_CATALOG").unwrap_or_else(|| DEFAULT_CATALOG.into());
        let web_root = lookup("FILAMENT_WEB_ROOT").unwrap_or_else(|| DEFAULT_WEB_ROOT.into());
        let tailscale_api =
            lookup("TAILSCALE_API_URL").unwrap_or_else(|| DEFAULT_TAILSCALE_API.into());
        Ok(Self {
            mode,
            database_url,
            public_url,
            bind,
            catalog: catalog.into(),
            web_root: web_root.into(),
            tailscale_api,
        })
    }
}

/// `prism3d`'s first migration created the tables this service's migrations change (ADR 0015), so
/// the service waits for `prism3d` by refusing to start, and is restarted, until they exist.
async fn workshop_tables_exist(pool: &PgPool) -> Result<(), String> {
    let spools: Option<String> = sqlx::query_scalar("select to_regclass('spools')::text")
        .fetch_one(pool)
        .await
        .map_err(|error| format!("database check failed: {error}"))?;
    match spools {
        Some(_) => Ok(()),
        None => {
            Err("the spool tables do not exist yet: prism3d creates them, so start it first".into())
        }
    }
}

/// Only the bundle may start without a local deployment key.
pub async fn start(settings: &Settings) -> Result<(TcpListener, Router), String> {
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
    Ok((listener, app(state, &settings.web_root, None)))
}

/// Start a local host with no settings key. Confirmed keyless local models
/// still work; personal provider credentials require `start_standalone`.
pub async fn start_with_identity(
    settings: &Settings,
    key: SessionKey,
    providers: Vec<Provider>,
) -> Result<(TcpListener, Router), String> {
    start_standalone(
        settings,
        LocalConfig {
            session_key: key,
            providers,
            settings_key: None,
            replace_settings_key: false,
        },
    )
    .await
}

/// Mount local authentication and AI only on a standalone database.
pub async fn start_standalone(
    settings: &Settings,
    config: LocalConfig,
) -> Result<(TcpListener, Router), String> {
    if settings.mode != Mode::Standalone {
        return Err("bundled Filament uses Prism3D sign-in".into());
    }
    let (listener, state) = prepare(settings).await?;
    let host = standalone::host(settings, state.pool.clone(), config).await?;
    Ok((listener, app(state, &settings.web_root, Some(host))))
}

/// Finish migrations and load the catalog before accepting any requests.
async fn prepare(settings: &Settings) -> Result<(TcpListener, AppState), String> {
    let catalog = catalog::load(&settings.catalog)?;
    let pool = PgPool::connect(&settings.database_url)
        .await
        .map_err(|error| format!("database connection failed: {error}"))?;
    match settings.mode {
        Mode::Bundled => {
            workshop_tables_exist(&pool).await?;
            migrate(&pool).await
        }
        Mode::Standalone => migrate_standalone(&pool).await,
        Mode::HomeAssistant => migrate_home_assistant(&pool).await,
    }
    .map_err(|error| format!("database migration failed: {error}"))?;
    let refreshed = details::refresh(&pool, &catalog).await?;
    tracing::info!(refreshed, "spool details refreshed from the catalog");
    let listener = TcpListener::bind(settings.bind)
        .await
        .map_err(|error| format!("bind failed: {error}"))?;
    if settings.mode.has_printers() {
        tokio::spawn(printer_moves::watch(pool.clone()));
    }
    tokio::spawn(automatic::watch(pool.clone()));
    let tailscale = tailscale::api::Api::new(&settings.tailscale_api);
    if settings.mode != Mode::HomeAssistant {
        tokio::spawn(tailscale::watch(pool.clone(), tailscale.clone()));
    }
    let changes = changes::Changes::default();
    // The listener's own pool, so the service's pool can close while it holds its connection.
    let listener_pool = sqlx::postgres::PgPoolOptions::new()
        .max_connections(1)
        .connect_lazy_with((*pool.connect_options()).clone());
    let listening = changes::listen(&listener_pool)
        .await
        .map_err(|error| format!("listening for changes failed: {error}"))?;
    tokio::spawn(changes::watch(listener_pool, changes.clone(), listening));
    let state = AppState {
        mode: settings.mode,
        pool,
        catalog: Arc::new(catalog),
        public_url: settings.public_url.as_str().into(),
        changes,
        tailscale,
    };
    Ok((listener, state))
}

/// Opens the catalog in `folder` as startup does, and refuses a missing one, or one with an
/// erratum the filament page could not read, which startup would skip. The image build runs
/// it, so an image never carries a catalog the service would refuse. Answers what it holds.
pub fn check_catalog(folder: &Path) -> Result<String, String> {
    let catalog = Catalog::open(folder)
        .map_err(|error| format!("filament catalog unreadable: {error}"))?
        .ok_or_else(|| format!("no filament catalog in {}", folder.display()))?;
    // A running service skips an erratum it could not read; an image never carries one.
    catalog
        .check_errata()
        .map_err(|error| format!("filament catalog unreadable: {error}"))?;
    let overview = catalog
        .overview()
        .map_err(|error| format!("filament catalog unreadable: {error}"))?;
    Ok(format!(
        "filament catalog {}: {} filaments from {} brands",
        overview.version.unwrap_or("without a version"),
        overview.filament_count,
        overview.brand_count
    ))
}

/// Reads the settings, starts, and serves until the server stops.
pub async fn run(lookup: impl Fn(&str) -> Option<String>) -> Result<(), String> {
    let settings = Settings::from_lookup(&lookup)?;
    let (listener, router) = match settings.mode {
        Mode::Bundled => start(&settings).await?,
        Mode::Standalone => start_standalone(&settings, standalone::configuration(lookup)?).await?,
        Mode::HomeAssistant => return ingress::run(&settings, lookup).await,
    };
    serve(listener, router).await
}

/// Answers requests until the server stops.
pub async fn serve(listener: TcpListener, router: Router) -> Result<(), String> {
    axum::serve(
        listener,
        router.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .await
    .map_err(|error| format!("server failed: {error}"))
}

/// The service's routes, with a change stream that nothing feeds: for a test of the routes alone.
pub fn router(pool: PgPool, catalog: Catalog, web_root: &Path, public_url: &str) -> Router {
    let state = AppState {
        mode: Mode::Bundled,
        pool,
        catalog: Arc::new(catalog),
        public_url: public_url.into(),
        changes: changes::Changes::default(),
        tailscale: tailscale::api::Api::new(tailscale::api::DEFAULT_API),
    };
    app(state, web_root, None)
}

fn private_routes(state: &AppState) -> Router<AppState> {
    let inventory = Router::new()
        .merge(automatic::routes())
        .merge(catalog::routes())
        .merge(changes::routes())
        .merge(import_commit::routes())
        .merge(import_preview::routes())
        .merge(invoice_review::routes())
        .merge(purchases::routes())
        .merge(labels::routes())
        .merge(place_climate::routes())
        .merge(spools::routes());
    let inventory = if state.mode.has_printers() {
        inventory
            .merge(printer_slot::routes())
            .merge(rfid_tags::routes())
    } else {
        inventory
    };
    let settings = match state.mode {
        Mode::HomeAssistant => spoolman::addresses::manual_routes(),
        _ => spoolman::addresses::routes()
            .merge(trusted_proxies::routes())
            .merge(tailscale::routes()),
    };
    inventory
        .route_layer(axum::middleware::from_fn(access::inventory))
        .merge(settings.route_layer(axum::middleware::from_fn(access::administration)))
}

fn app(state: AppState, web_root: &Path, host: Option<standalone::LocalHost>) -> Router {
    let private = private_routes(&state);
    let clients =
        api_clients::routes().route_layer(axum::middleware::from_fn(access::administration));
    let public = api_token::routes().merge(public_api::routes());
    let routes = match host {
        Some(host) => standalone::routes(host, private, clients, public, state.clone()),
        None => private
            .merge(clients)
            .merge(public)
            .merge(web::bundled(web_root, state.clone())),
    };
    routes
        // Don't let a cache reuse a Member's purchase details or an Admin's settings.
        .route_layer(SetResponseHeaderLayer::if_not_present(
            header::CACHE_CONTROL,
            header::HeaderValue::from_static("private, no-store"),
        ))
        .route("/api/filament/health", get(health))
        .merge(spoolman::routes(state.clone()))
        // The login screen needs its scripts even when the app requires a session.
        .nest_service(
            "/filament/assets",
            tower_http::services::ServeDir::new(web_root.join("assets")),
        )
        .with_state(state)
}

async fn health() -> &'static str {
    "ok"
}
