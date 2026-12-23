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
mod bundled;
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
pub mod inventory;
mod invoice_review;
mod label_preview;
mod labels;
mod link_suggest;
mod linking;
pub mod machines;
mod migrations;
mod mode;
mod moving;
pub mod my_spools;
mod network;
mod number;
mod one_spool;
pub mod place_climate;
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
mod start_error;
mod startup;
mod tag_links;
mod tags;
mod tailscale;
mod to_choose;
mod trusted_proxies;
mod used_up;
mod web;

use std::path::Path;
use std::sync::Arc;

use axum::Router;
use axum::http::header;
use axum::routing::get;
use filament::catalog::Catalog;
use prism3d_host::{Host, LocalIdentity};
use sqlx::PgPool;
use tower_http::set_header::SetResponseHeaderLayer;

pub use place_climate::Sources;

pub use bundled::ProxyIngress;
pub use catalog::{CatalogRefused, check as check_catalog};
pub use changes::Changes;
pub use failure::Failure;
pub use ingress::{HomeAssistant, start_home_assistant};
pub use migrations::{
    MIGRATION_HISTORY, bundled_migrator, migrate, migrate_home_assistant, migrate_standalone,
};
pub use mode::Mode;
pub use prism3d_host::LocalConfig;
pub use standalone::{PermissionsError, permissions_command};
pub use start_error::StartError;
use startup::prepare;
pub use startup::{
    BundlePorts, DEFAULT_CATALOG, DEFAULT_TAILSCALE_API, DEFAULT_WEB_ROOT, Settings, mount, run,
    serve, start, start_fixture_with_machines, start_standalone, start_with_identity,
};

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
    pub machines: Option<Arc<machines::Machines>>,
    pub(crate) identity: Option<Arc<LocalIdentity>>,
}

/// The service's routes, with a change stream that nothing feeds: for a test of the routes alone.
pub fn router(pool: PgPool, catalog: Catalog, web_root: &Path, public_url: &str) -> Router {
    let sources = Sources::from_host_database(pool.clone());
    let state = AppState {
        mode: Mode::Bundled,
        pool,
        catalog: Arc::new(catalog),
        public_url: public_url.into(),
        changes: changes::Changes::default(),
        tailscale: tailscale::api::Api::new(tailscale::api::DEFAULT_API),
        machines: None,
        identity: None,
    };
    app(state, web_root, Admission::Fixture, sources)
}

fn private_routes(state: &AppState, sources: Sources) -> Router<AppState> {
    let dryer_routes = if state.mode == Mode::Bundled {
        automatic::routes_with_sources(sources.clone())
    } else {
        automatic::routes()
    };
    let inventory = Router::new()
        .merge(dryer_routes)
        .merge(catalog::routes())
        .merge(changes::routes())
        .merge(import_commit::routes())
        .merge(import_preview::routes())
        .merge(invoice_review::routes())
        .merge(purchases::routes())
        .merge(labels::routes())
        .merge(place_climate::routes(sources))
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

enum Admission {
    Bundled(Host, Arc<LocalIdentity>, &'static str),
    Standalone(standalone::LocalHost),
    Fixture,
}

fn app(state: AppState, web_root: &Path, host: Admission, sources: Sources) -> Router {
    let private = private_routes(&state, sources);
    let clients =
        api_clients::routes().route_layer(axum::middleware::from_fn(access::administration));
    let public = api_token::routes().merge(public_api::routes());
    let routes = match host {
        Admission::Standalone(host) => {
            standalone::routes(host, private, clients, public, state.clone())
                .route("/api/filament/health", get(health))
        }
        Admission::Bundled(host, identity, document) => bundled::routes(
            host,
            identity,
            private,
            clients,
            public,
            web::bundle_document(web_root, state.clone(), document),
        ),
        Admission::Fixture => private
            .merge(clients)
            .merge(public)
            .merge(web::bundled(web_root, state.clone()))
            .route("/api/filament/health", get(health)),
    };
    let sanitize = state.identity.is_some();
    let routes = routes
        // Don't let a cache reuse a Member's purchase details or an Admin's settings.
        .route_layer(SetResponseHeaderLayer::if_not_present(
            header::CACHE_CONTROL,
            header::HeaderValue::from_static("private, no-store"),
        ))
        .merge(spoolman::routes(state.clone()))
        // The login screen needs its scripts even when the app requires a session.
        .nest_service(
            "/filament/assets",
            tower_http::services::ServeDir::new(web_root.join("assets")),
        )
        .with_state(state);
    if sanitize {
        routes.layer(axum::middleware::from_fn(bundled::sanitize))
    } else {
        routes
    }
}

async fn health() -> &'static str {
    "ok"
}
