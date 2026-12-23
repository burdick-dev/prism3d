//! In the bundle Caddy asks Prism3D for an admission decision. The standalone
//! release mounts the common Host locally. Select the gate with each route
//! group, never from a client-supplied URL prefix or a query parameter.

use axum::Router;
use axum::response::Redirect;
use axum::routing::get;
use prism3d_host::{
    HomeAssistantMonitor, LocalConfig, admission, prepare_local, settings_routes, sign_in_routes,
};
use prism3d_identity::sign_in::Target;
use prism3d_identity::{Host, Product, bootstrap};
use sqlx::PgPool;

use crate::start_error::unread;
use crate::{AppState, Mode, Settings, StartError};

pub struct LocalHost {
    identity: Host,
    settings: Router,
}

pub async fn host(
    settings: &Settings,
    pool: PgPool,
    config: LocalConfig,
) -> Result<LocalHost, StartError> {
    let web_index = crate::web::standalone_index(&settings.web_root).await?;
    let host = prepare_local(
        config,
        pool.clone(),
        Product::Filament,
        settings.public_url.clone(),
        web_index,
    )
    .await?;
    if let Some(code) = host.setup_code {
        tracing::warn!("No one has signed in yet. Setup code: {code}");
    }
    let home_assistant = HomeAssistantMonitor::start(&pool)
        .await
        .map_err(unread("Cannot load Home Assistant settings"))?;
    let settings = settings_routes(
        &host.identity,
        host.settings_key,
        Default::default(),
        home_assistant,
    );
    Ok(LocalHost {
        identity: host.identity,
        settings,
    })
}

pub fn routes(
    local: LocalHost,
    private: Router<AppState>,
    clients: Router<AppState>,
    public: Router<AppState>,
    state: AppState,
) -> Router<AppState> {
    let host = local.identity;
    let entry = crate::web::standalone_document(host.web_index.clone());
    let pages = crate::web::pages(entry.clone(), state);
    admission::admit_routes(host.clone(), Target::Inventory, private)
        .merge(admission::admit_routes(
            host.clone(),
            Target::Clients,
            clients,
        ))
        .merge(admission::public_api_routes(host.clone(), public))
        .merge(admission::admit_documents(host.clone(), pages))
        .route(
            "/settings",
            admission::settings_document(host.clone(), entry),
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
    #[error("Start standalone Filament on its own database first")]
    NotStandaloneDatabase,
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

/// Deployment shell only. Check the existing standalone history before
/// accessing profiles; never migrate or rotate a setup code from this command.
pub async fn permissions_command(
    args: &[String],
    lookup: impl Fn(&str) -> Option<String>,
) -> Result<String, PermissionsError> {
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    if !matches!(args.as_slice(), ["permissions", "list" | "recover-admin"]) {
        return Err("Usage: filament-service permissions list | recover-admin".into());
    }
    if Mode::parse(lookup("FILAMENT_MODE").as_deref())? != Mode::Standalone {
        return Err("bundled Filament uses Prism3D sign-in".into());
    }
    let pool = PgPool::connect(&lookup("DATABASE_URL").ok_or("DATABASE_URL is required")?)
        .await
        .map_err(unread("Cannot open Filament database"))?;
    let local: bool = sqlx::query_scalar(
        "select count(*)=2 from _filament_migrations where version in (0,33) and success",
    )
    .fetch_one(&pool)
    .await
    .map_err(unread("Cannot verify standalone migrations"))?;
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
