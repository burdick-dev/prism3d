//! In the bundle Caddy asks Prism3D for an admission decision. The standalone
//! release mounts the common Host locally. Select the gate with each route
//! group, never from a client-supplied URL prefix or a query parameter.

use axum::response::Redirect;
use axum::routing::get;
use axum::{Extension, Router};
use prism3d_host::{
    HomeAssistantMonitor, Host, HostDatabaseConfig, HostPool, LocalConfig, StartupError, admission,
    help_documents, prepare_local, settings_routes, sign_in_routes,
};
use prism3d_identity::sign_in::Target;
use prism3d_identity::{Product, bootstrap};

use crate::{AppState, Mode, Settings, StartError};
use crate::{access::LocalAuthority, start_error::unread};

pub struct LocalHost {
    identity: Host,
    settings: Router,
}

pub async fn host(
    settings: &Settings,
    pool: HostPool,
    config: LocalConfig,
    home_assistant: HomeAssistantMonitor,
    lookup: impl Fn(&str) -> Option<String>,
) -> Result<LocalHost, StartError> {
    let web_index = crate::web::standalone_index(&settings.web_root).await?;
    let host = prepare_local(
        config,
        pool,
        Product::Filament,
        settings.public_url.clone(),
        web_index,
    )
    .await?;
    if let Some(code) = host.setup_code {
        tracing::warn!("No one has signed in yet. Setup code: {code}");
    }
    let routes = settings_routes(
        &host.identity,
        host.settings_key,
        Default::default(),
        home_assistant,
    );
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    let routes = routes.merge(prism3d_host::storage::local_routes(
        std::sync::Arc::new(prism3d_host::LocalIdentity::new(host.identity.clone())),
        storage(&host.identity.pool, settings, lookup).await?,
    ));
    Ok(LocalHost {
        identity: host.identity,
        settings: routes,
    })
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(super) async fn storage(
    host: &HostPool,
    settings: &Settings,
    lookup: impl Fn(&str) -> Option<String>,
) -> Result<Option<prism3d_host::storage::Mount>, StartError> {
    let sqlite = host.sqlite().map(sqlx::SqlitePool::connect_options);
    let volume = sqlite
        .as_ref()
        .map(|db| db.get_filename())
        .or(match &settings.database {
            crate::DatabaseConfig::Sqlite(path) => Some(path.as_path()),
            crate::DatabaseConfig::Postgres(_) => None,
        });
    Ok(prism3d_host::storage::Mount::standalone(volume, |key| lookup(key).map(Into::into)).await?)
}

pub fn routes(
    local: LocalHost,
    private: Router<AppState>,
    clients: Router<AppState>,
    public: Router<AppState>,
    state: AppState,
) -> Router<AppState> {
    let host = local.identity;
    let authority = Extension(LocalAuthority(host.pool.clone()));
    let pages = crate::web::pages(admission::release_document(&host), state);
    admission::admit_routes(
        host.clone(),
        Target::Inventory,
        private.layer(authority.clone()),
    )
    .merge(admission::admit_routes(
        host.clone(),
        Target::Clients,
        clients.layer(authority),
    ))
    .merge(admission::public_api_routes(host.clone(), public))
    .merge(admission::admit_documents(host.clone(), pages))
    .merge(help_documents(admission::admitted_document(
        host.clone(),
        Target::Inventory,
    )))
    .route(
        "/settings",
        admission::admitted_document(host.clone(), Target::Profile),
    )
    .route("/", get(|| async { Redirect::to("/filament") }))
    // Host settings authenticate even in open mode. The inventory gate
    // would strip the cookie or admit a read-only Guest.
    .merge(local.settings.with_state(()))
    .merge(sign_in_routes(host).with_state(()))
}

/// Why a deployment-shell permissions command was refused.
#[derive(Debug, thiserror::Error)]
pub enum PermissionsError {
    #[error("Start standalone Filament with a local Host database first")]
    NotStandaloneDatabase,
    #[error(transparent)]
    Host(#[from] StartupError),
    #[error("{0}")]
    Refused(String),
}

impl From<String> for PermissionsError {
    fn from(message: String) -> Self {
        Self::Refused(message)
    }
}

impl From<&str> for PermissionsError {
    fn from(message: &str) -> Self {
        Self::Refused(message.into())
    }
}

/// Deployment shell only. Check the existing Host history and local mode before
/// accessing profiles; never migrate or rotate a setup code from this command.
pub async fn permissions_command(
    args: &[String],
    lookup: impl Fn(&str) -> Option<String>,
) -> Result<String, PermissionsError> {
    permissions_with(args, &lookup, || HostDatabaseConfig::from_lookup(&lookup)).await
}

/// Run a deployment-shell permissions command on the configured local Host.
///
/// # Errors
/// Refuses invalid commands, uninitialized or non-local databases, and failed operations.
pub async fn permissions_from_env(args: &[String]) -> Result<String, PermissionsError> {
    permissions_with(
        args,
        |name| std::env::var(name).ok(),
        HostDatabaseConfig::from_env,
    )
    .await
}

async fn permissions_with(
    args: &[String],
    lookup: impl Fn(&str) -> Option<String>,
    database: impl FnOnce() -> Result<HostDatabaseConfig, StartupError>,
) -> Result<String, PermissionsError> {
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    if !matches!(args.as_slice(), ["permissions", "list" | "recover-admin"]) {
        return Err("Usage: filament-service permissions list | recover-admin".into());
    }
    if Mode::parse(lookup("FILAMENT_MODE").as_deref())? != Mode::Standalone {
        return Err("bundled Filament uses Prism3D sign-in".into());
    }
    let pool = database()?
        .connect_existing()
        .await
        .map_err(unread("Cannot open Host database"))?;
    let local = prism3d_host::validate_local_database(&pool)
        .await
        .map_err(unread("Cannot verify the local Host database"))?;
    if !local {
        return Err(PermissionsError::NotStandaloneDatabase);
    }
    let output = if args[1] == "list" {
        let roster = bootstrap::roster(&pool).await.map_err(|e| e.to_string())?;
        serde_json::to_string(&roster).map_err(|e| e.to_string())
    } else {
        bootstrap::recovery_code(&pool)
            .await
            .map_err(|e| e.to_string())
    };
    Ok(output?)
}
