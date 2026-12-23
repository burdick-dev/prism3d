//! One Home Assistant host per installation (ADR 0011). Printer controls
//! remain in Prism3D. Filament owns the bindings, never a second connection.

mod climate_readings;
mod http;
mod monitor;
mod observations;
/// In-process release wiring for Filament's current place sensor projection.
pub mod place_sensors;
mod store;

use std::sync::Arc;

use axum::extract::{Request, State};
use axum::http::StatusCode;
use axum::middleware::{self, Next};
use axum::response::Response;
use axum::routing::get;
use axum::{Json, Router};
use prism3d_contracts::host::source_bindings_v1::SourceBindingsGrant;
use prism3d_home_assistant_protocol::{client, devices};
use prism3d_identity::ingress::{Ingress, VerifiedUser};
use prism3d_identity::sign_in::permissions::{self, Access, Action};
use prism3d_identity::{Host, error};
use sqlx::PgPool;

use error::{ApiError, ApiResult, internal};
pub use monitor::HomeAssistantMonitor;
pub use observations::{SensorReading, current_readings};
pub use prism3d_home_assistant_protocol::client::{Connect, Error as ProviderError, Socket};
pub use store::{SavedConnection, load as load_manual_connection};

#[derive(Clone)]
struct Manual {
    host: Host,
    home_assistant: HomeAssistantMonitor,
}

impl std::ops::Deref for Manual {
    type Target = Host;

    fn deref(&self) -> &Host {
        &self.host
    }
}

#[derive(Clone)]
struct Sensors {
    pool: PgPool,
    places: place_sensors::Places,
    managed: Option<store::SavedConnection>,
    printers: bool,
}

impl Sensors {
    async fn connection(&self) -> ApiResult<store::SavedConnection> {
        if let Some(saved) = &self.managed {
            return Ok(saved.clone());
        }
        store::load(&self.pool)
            .await
            .map_err(internal("read Home Assistant connection"))?
            .ok_or(ApiError::Conflict("Home Assistant is not connected."))
    }
}

/// Both self-hosted products use the same local authentication and Settings.
pub fn manual_routes(host: Host, home_assistant: HomeAssistantMonitor) -> Router {
    let sensors = Sensors {
        pool: host.pool.clone(),
        places: home_assistant.places.clone(),
        managed: None,
        printers: matches!(host.product, prism3d_identity::Product::Prism3D),
    };
    http::routes()
        .with_state(Manual {
            host: host.clone(),
            home_assistant,
        })
        .merge(sensor_routes(sensors))
        .route_layer(middleware::from_fn_with_state(host, local))
}

async fn local_access(host: &Host, headers: &axum::http::HeaderMap) -> ApiResult<Access> {
    permissions::current(host, headers)
        .await
        .map_err(internal("check Home Assistant access"))?
        .ok_or(ApiError::Status(StatusCode::UNAUTHORIZED))
}

async fn local(State(host): State<Host>, mut request: Request, next: Next) -> ApiResult {
    let headers = request.headers().clone();
    let access = local_access(&host, &headers).await?;
    request.extensions_mut().insert(access.clone());
    let response = next.run(request).await;
    // Discovery and snapshots can wait on Core. Never release them to a
    // session that expired or changed role while the provider was answering.
    if response.status() == StatusCode::OK && local_access(&host, &headers).await? != access {
        return Err(ApiError::Status(StatusCode::FORBIDDEN));
    }
    Ok(response)
}

/// Only mount behind the host's ingress gate. No connection editor, saved
/// token, test endpoint or manual fallback exists in this distribution.
pub async fn supervisor_routes(pool: PgPool, ingress: Ingress) -> sqlx::Result<Router> {
    supervisor_routes_with_places(pool, ingress, place_sensors::Places::Shared).await
}

/// Mount Supervisor sensors through Filament's registered projection, never its database.
///
/// # Errors
/// Returns a database error if the Host's provisioned Supervisor source cannot be read.
pub async fn supervisor_routes_with_filament(
    pool: PgPool,
    ingress: Ingress,
    sensors: Arc<dyn place_sensors::PlaceSensors>,
    grant: SourceBindingsGrant,
) -> sqlx::Result<Router> {
    supervisor_routes_with_places(
        pool,
        ingress,
        place_sensors::Places::Separate {
            sensors,
            grant: Arc::new(grant),
        },
    )
    .await
}

async fn supervisor_routes_with_places(
    pool: PgPool,
    ingress: Ingress,
    places: place_sensors::Places,
) -> sqlx::Result<Router> {
    let (url, source_id, revision) =
        sqlx::query_as("select url, source_id, revision from home_assistant_connection")
            .fetch_one(&pool)
            .await?;
    let connection = store::SavedConnection {
        credentials: store::Connection {
            url,
            auth: store::Auth::Supervisor(ingress),
        },
        source_id,
        revision,
    };
    let monitor = HomeAssistantMonitor::managed(&pool, connection.clone(), places.clone());
    let status = get(move || async move {
        Json(
            monitor
                .lock()
                .await
                .status(revision)
                .unwrap_or(monitor::Status::Checking),
        )
    });
    Ok(sensor_routes(Sensors {
        pool,
        places,
        managed: Some(connection),
        printers: false,
    })
    .route("/api/settings/home-assistant/status", status)
    .route_layer(middleware::from_fn(supervisor)))
}

async fn supervisor(mut request: Request, next: Next) -> ApiResult<Response> {
    let user = request
        .extensions()
        .get::<VerifiedUser>()
        .cloned()
        .ok_or(ApiError::Ingress(StatusCode::UNAUTHORIZED))?;
    let access = user.access();
    request.extensions_mut().insert(access);
    let response = next.run(request).await;
    if response.status() == StatusCode::OK {
        user.authorize(Action::ViewWorkshop)
            .await
            .map_err(ApiError::Ingress)?;
    }
    Ok(response)
}

async fn admin(request: Request, next: Next) -> Result<Response, StatusCode> {
    match request.extensions().get::<Access>() {
        Some(access) if access.allows(Action::Administer) => Ok(next.run(request).await),
        Some(Access::Member { .. }) => Err(StatusCode::FORBIDDEN),
        _ => Err(StatusCode::UNAUTHORIZED),
    }
}

fn sensor_routes(sensors: Sensors) -> Router {
    Router::new()
        .route("/api/settings/home-assistant/devices", get(http::discover))
        .route_layer(middleware::from_fn(admin))
        .merge(climate_readings::routes())
        .with_state(sensors)
}
