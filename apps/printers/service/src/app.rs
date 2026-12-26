//! Initialize one Machines runtime and register its routes. Deployment selects
//! inputs and mounts its router; this module never starts a Host.

use std::{path::Path, sync::Arc, time::Duration};

use crate::database::Pool;
use crate::permissions::Authority;
use crate::{BambuTrust, Cameras, Catalog, Changes, Sessions, printers};
use axum::{
    Router, middleware,
    routing::{MethodRouter, get},
};

/// In the bundle this is the already migrated workshop schema. The database
/// port intentionally makes no migration or database selection here.
pub struct Ports {
    pub pool: Pool,
    pub http: reqwest::Client,
    pub identity: Arc<dyn Authority>,
    pub source_configuration: crate::SourceConfiguration,
    pub power_provider: Arc<dyn crate::PowerProvider>,
}

/// One equipment registry, shared by views, route handlers and workers.
pub struct Equipment {
    pub sessions: Sessions,
    pub cameras: Cameras,
    pub filaments: Arc<Catalog>,
}

impl Equipment {
    pub fn configured(catalog: &Path, usb_cameras: &str) -> Result<Self, String> {
        let trust = BambuTrust::default();
        let cameras = Cameras::new(Duration::from_secs(10))
            .trusting_bambu(trust.clone())
            .with_usb_mode(usb_cameras)?;
        let sessions = Sessions::default()
            .trusting_bambu(trust)
            .seeing(cameras.clone());
        Ok(Self {
            sessions,
            cameras,
            filaments: Arc::new(Catalog::load(catalog)),
        })
    }
}

#[derive(Clone)]
pub struct Runtime(pub(crate) AppState);

#[derive(Clone)]
pub(crate) struct AppState {
    pub(crate) pool: Pool,
    pub(crate) clips: Option<Arc<crate::ClipStorage>>,
    pub(crate) http: reqwest::Client,
    pub(crate) identity: Arc<dyn Authority>,
    pub(crate) source_configuration: crate::SourceConfiguration,
    pub(crate) power_provider: Arc<dyn crate::PowerProvider>,
    pub(crate) sessions: Sessions,
    pub(crate) cameras: Cameras,
    pub(crate) filaments: Arc<Catalog>,
    pub(crate) changes: Changes,
}

impl Runtime {
    /// Subscribe to committed changes before restoring sessions.
    pub async fn initialize(ports: Ports, equipment: Equipment) -> Result<Self, sqlx::Error> {
        Self::initialize_with_storage(ports, equipment, None).await
    }

    /// Bind the release's Machines grant before starting routes or workers.
    /// Existing inline clips remain readable until explicitly migrated.
    pub async fn initialize_with_storage(
        ports: Ports,
        equipment: Equipment,
        clips: Option<Arc<crate::ClipStorage>>,
    ) -> Result<Self, sqlx::Error> {
        crate::ClipStorage::bind(&ports.pool, clips.as_deref()).await?;
        let changes = Changes::start(
            ports.pool.clone(),
            equipment.filaments.clone(),
            equipment.sessions.clone(),
        )
        .await?;
        Ok(Self(AppState {
            pool: ports.pool,
            clips,
            http: ports.http,
            identity: ports.identity,
            source_configuration: ports.source_configuration,
            power_provider: ports.power_provider,
            sessions: equipment.sessions,
            cameras: equipment.cameras,
            filaments: equipment.filaments,
            changes,
        }))
    }

    /// Resume saved equipment before reporting release readiness.
    pub async fn resume(&self) -> Result<(), sqlx::Error> {
        printers::resume(&self.0.pool, &self.0.http, &self.0.sessions).await
    }

    pub async fn run_timelapses(&self) {
        printers::run_with_storage(&self.0.pool, &self.0.sessions, self.0.clips.as_deref()).await;
    }

    pub fn sessions(&self) -> &Sessions {
        &self.0.sessions
    }

    pub fn cameras(&self) -> &Cameras {
        &self.0.cameras
    }

    /// Filament's authoritative revision changed (or must be reread).
    /// Refresh Workshop's composed view without holding any inventory state
    /// or sending anything to the equipment sessions.
    pub fn invalidate_filament_view(&self) {
        self.0.changes.invalidate_filament_view();
    }

    pub fn routes(&self) -> Router {
        printers::routes()
            .merge(crate::home_assistant::routes())
            .route_layer(middleware::from_fn_with_state(
                self.0.clone(),
                printers::authorize,
            ))
            // Overlay links carry a narrow grant, never workshop credentials.
            .merge(printers::overlay_routes())
            .merge(crate::profile_preference_routes())
            .with_state(self.0.clone())
    }

    /// This is a release-selected fallback, not the Host shell.
    pub fn workshop_fallback(&self) -> MethodRouter {
        get(printers::workshop_fallback).with_state(self.0.clone())
    }
}
