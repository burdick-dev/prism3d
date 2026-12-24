//! Sign-in, shared settings and shell routing for a release. The release
//! supplies its app routes and already-migrated database.

use std::path::Path;
use std::sync::Arc;

use axum::Router;
use axum::http::header;
use axum::routing::{MethodRouter, get};
use prism3d_contracts::host::source_bindings_v1::SourceBindingsGrant;
use prism3d_home_assistant::place_sensors::PlaceSensors;
use prism3d_identity::ingress::{Ingress, VerifiedUser};
use sqlx::PgPool;
use sqlx::migrate::Migrator;
use tower_http::services::ServeDir;
use tower_http::set_header::SetResponseHeaderLayer;

pub mod admission;
mod config;
mod identity;
mod pages;
mod release;
/// Postgres implementation of the Host's configured source contract.
pub mod source_configuration;

pub use config::{
    BundleConfig, LocalConfig, PreparedLocal, StartupError, prepare_local, read_settings_key,
    web_root,
};
pub use identity::{LocalIdentity, LocalProductionSubmitters, hold_local_filament_administration};
pub use prism3d_ai::key_check::checked as checked_settings_key;
pub use prism3d_ai::{Reach, SettingsKey};
pub use prism3d_home_assistant::HomeAssistantMonitor;
pub use prism3d_identity::sign_in::routes as sign_in_routes;
pub use prism3d_identity::{Host, Product};
pub use release::WorkshopProfile;
pub use source_configuration::PostgresSourceConfiguration;

static MIGRATOR: Migrator = sqlx::migrate!();

/// Apply Host migrations before composing any app routes.
///
/// # Errors
/// Returns the migration error if the Host database is unavailable or its
/// migration history does not match.
pub async fn migrate(pool: &PgPool) -> Result<(), sqlx::migrate::MigrateError> {
    let mut connection = pool.acquire().await?;
    // Do not return a failed migrator's PostgreSQL advisory lock to the pool.
    connection.close_on_drop();
    MIGRATOR.run(&mut *connection).await
}

/// Check that an operator CLI is pointed at an initialized local Host, not
/// an inventory database, an unknown migration history, or a Supervisor Host.
/// This check never creates or changes records.
///
/// # Errors
/// Returns the database error if Host state cannot be read.
pub async fn validate_local_database(pool: &PgPool) -> sqlx::Result<bool> {
    let installed: bool =
        sqlx::query_scalar("select to_regclass('public._sqlx_migrations') is not null")
            .fetch_one(pool)
            .await?;
    if !installed {
        return Ok(false);
    }
    let history: Vec<(i64, Vec<u8>, bool)> = sqlx::query_as(
        "select version, checksum, success from public._sqlx_migrations order by version",
    )
    .fetch_all(pool)
    .await?;
    if history.len() != MIGRATOR.iter().count()
        || !MIGRATOR
            .iter()
            .zip(history)
            .all(|(expected, (version, checksum, success))| {
                success && version == expected.version && checksum == expected.checksum.as_ref()
            })
    {
        return Ok(false);
    }
    sqlx::query_scalar(
        "select not exists (select from public.home_assistant_connection where url = 'supervisor')",
    )
    .fetch_one(pool)
    .await
}

/// Keep the verified Supervisor profile ID for Host-owned personal settings.
/// The Supervisor remains the sole authority for ingress and grants.
///
/// # Errors
/// Returns the database error if the verified identity cannot be recorded.
pub async fn record_supervisor_profile(pool: &PgPool, user: &VerifiedUser) -> sqlx::Result<()> {
    sqlx::query(
        "insert into profiles (id, name, suspended, printer_ids)
         values ($1, 'Home Assistant user', true, '{}')
         on conflict (id) do nothing",
    )
    .bind(user.profile())
    .execute(pool)
    .await?;
    Ok(())
}

/// Serve the current release's Settings document only to a verified profile.
pub fn settings_document<S>(host: Host) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
{
    Router::new()
        .route("/settings", get(pages::settings))
        .with_state(host)
}

/// Mount the local Host's shared AI and Home Assistant settings routes.
pub fn settings_routes(
    host: &Host,
    settings_key: Option<Arc<SettingsKey>>,
    ai_reach: Reach,
    home_assistant: HomeAssistantMonitor,
) -> Router {
    prism3d_ai::routes(host.clone(), settings_key, ai_reach).merge(
        prism3d_home_assistant::manual_routes(host.clone(), home_assistant),
    )
}

/// Mount settings for the Supervisor listener, behind its verified ingress gate.
///
/// # Errors
/// Returns the database error if the Supervisor sensor source cannot be prepared.
pub async fn supervisor_settings_routes(
    pool: PgPool,
    ingress: Ingress,
    settings_key: Option<Arc<SettingsKey>>,
    ai_reach: Reach,
    sensors: Arc<dyn PlaceSensors>,
    grant: SourceBindingsGrant,
) -> Result<Router, sqlx::Error> {
    register_supervisor(&pool).await?;
    let routes = prism3d_home_assistant::supervisor_routes_with_filament(
        pool.clone(),
        ingress,
        sensors,
        grant,
    )
    .await?;
    Ok(prism3d_ai::ingress_routes(pool, settings_key, ai_reach).merge(routes))
}

/// Reserve the tokenless Supervisor source on first mount. Never overwrite
/// a manual source, adopt a local identity store, or rotate it on restart.
async fn register_supervisor(pool: &PgPool) -> sqlx::Result<()> {
    let mut tx = pool.begin().await?;
    sqlx::query(
        "insert into home_assistant_connection (url)
         select 'supervisor'
         where not exists (select from profiles) and not exists (select from join_codes)
         on conflict (singleton) do nothing",
    )
    .execute(&mut *tx)
    .await?;
    sqlx::query_scalar::<_, bool>(
        "select true from home_assistant_connection where url = 'supervisor' for share",
    )
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await
}

/// Mount the Host's shell, health and sign-in routes without any app installed.
pub fn host_routes(host: Host, web_root: &Path) -> Router {
    bundle_routes(host, web_root, None, Router::new())
}

/// Mount the shell, the proxy's sign-in checks and the release's installed apps.
/// A printer fallback also registers the printer document routes. The fallback
/// runs only after workshop admission and only if there is no built shell.
pub fn bundle_routes<S>(
    host: Host,
    web_root: &Path,
    workshop: Option<(WorkshopProfile, MethodRouter<S>)>,
    app_routes: Router<S>,
) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
{
    let (app_documents, printer_fallback) = workshop.map_or_else(
        || (Router::new(), None),
        |(profile, fallback)| (profile.pages(&host, web_root), Some(fallback)),
    );
    pages::routes(host.clone(), printer_fallback)
        .merge(settings_document(host.clone()))
        .merge(app_routes)
        .merge(app_documents)
        // The same URL can return different data after a grant or session change.
        .route_layer(SetResponseHeaderLayer::if_not_present(
            header::CACHE_CONTROL,
            header::HeaderValue::from_static("private, no-store"),
        ))
        .route("/health", get(|| async { "ok" }))
        .nest_service("/assets", ServeDir::new(web_root.join("assets")))
        .merge(sign_in_routes(host).with_state(()))
}
