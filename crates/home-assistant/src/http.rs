//! The workshop API for testing, saving, and using the Home Assistant connection.

use axum::Router;
use axum::extract::{Json, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{get, post};
use prism3d_host_db::{Read, Transaction};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{Sensors, client, devices, monitor, store};
use crate::Manual as AppState;
use crate::error::{ApiError, ApiResult, internal};
use crate::permissions::admin_write;

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/api/settings/home-assistant",
            get(show).put(save).delete(remove),
        )
        .route("/api/settings/home-assistant/test", post(test))
        .route_layer(axum::middleware::from_fn(super::admin))
}

#[derive(Default, Serialize)]
struct Settings {
    url: Option<String>,
    token_saved: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    revision: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    status: Option<monitor::Status>,
}

impl Settings {
    fn saved(url: String, revision: Uuid, status: Option<monitor::Status>) -> Self {
        Self {
            token_saved: true,
            url: Some(url),
            revision: Some(revision),
            status,
        }
    }
}

#[derive(Deserialize)]
struct Draft {
    url: String,
    token: Option<String>,
}

#[derive(Deserialize)]
struct Removal {
    revision: Uuid,
}

const CONNECTION_CHANGED: ApiError = ApiError::CodedConflict {
    code: "home_assistant_connection_changed",
    reason: "The saved Home Assistant connection changed. Reload settings and try again.",
};

enum PreparedConnection {
    Draft(store::Connection),
    Saved(PreparedRecheck),
}

struct PreparedRecheck {
    connection: store::SavedConnection,
    check: monitor::Recheck,
}

impl PreparedConnection {
    fn credentials(&self) -> &store::Connection {
        match self {
            Self::Draft(credentials) => credentials,
            Self::Saved(saved) => &saved.connection.credentials,
        }
    }
}

async fn show(State(app): State<AppState>) -> ApiResult<Json<Settings>> {
    let current = app.home_assistant.lock().await;
    let summary = store::summary(&app.pool)
        .await
        .map_err(internal("read Home Assistant settings"))?;
    Ok(Json(match summary {
        Some((url, revision)) => Settings::saved(url, revision, current.status(revision)),
        None => Settings::default(),
    }))
}

async fn test(
    State(app): State<AppState>,
    headers: HeaderMap,
    Json(draft): Json<Draft>,
) -> ApiResult<StatusCode> {
    let prepared = prepare(&app, &draft).await?;
    let result = client::check(prepared.credentials()).await;
    if let PreparedConnection::Saved(saved) = prepared {
        let mut current = app.home_assistant.lock().await;
        let mut tx = admin_write(&app, &headers).await?;
        verify_recheck(&mut tx, &current, &saved).await?;
        current.apply_test_result(saved.connection, result);
    }
    result.map_err(connection_error)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn save(
    State(app): State<AppState>,
    headers: HeaderMap,
    Json(draft): Json<Draft>,
) -> ApiResult<Json<Settings>> {
    match prepare(&app, &draft).await? {
        PreparedConnection::Draft(credentials) => save_draft(app, headers, credentials).await,
        PreparedConnection::Saved(saved) => {
            let result = client::check(&saved.connection.credentials).await;
            let mut current = app.home_assistant.lock().await;
            let mut tx = admin_write(&app, &headers).await?;
            verify_recheck(&mut tx, &current, &saved).await?;
            result.map_err(connection_error)?;
            let connection = saved.connection;
            Ok(verified_settings(
                &mut current,
                connection.revision,
                connection.credentials,
            ))
        }
    }
}

async fn save_draft(
    app: AppState,
    headers: HeaderMap,
    credentials: store::Connection,
) -> ApiResult<Json<Settings>> {
    // Capture both versions, then release the lock before contacting Home Assistant.
    let (revision, generation) = {
        let current = app.home_assistant.lock().await;
        let revision = store::revision(Read::Pool(&app.pool))
            .await
            .map_err(internal("read Home Assistant settings revision"))?;
        (revision, current.generation())
    };
    client::check(&credentials)
        .await
        .map_err(connection_error)?;
    // Once storage can change, finish updating its monitor even if the HTTP client leaves.
    tokio::spawn(commit_draft(
        app,
        headers,
        credentials,
        revision,
        generation,
    ))
    .await
    .map_err(internal("apply Home Assistant settings"))?
}

async fn commit_draft(
    app: AppState,
    headers: HeaderMap,
    credentials: store::Connection,
    expected_revision: Option<Uuid>,
    generation: u64,
) -> ApiResult<Json<Settings>> {
    let mut current = app.home_assistant.lock().await;
    if current.generation() != generation {
        return Err(CONNECTION_CHANGED);
    }
    let tx = admin_write(&app, &headers).await?;
    let revision = store::save(
        tx,
        &app.home_assistant.places,
        app.home_assistant.power_bindings.as_ref(),
        &credentials,
        expected_revision,
    )
    .await
    .map_err(write_error("save Home Assistant settings"))?;
    current.configuration_changed();
    Ok(verified_settings(&mut current, revision, credentials))
}

fn verified_settings(
    current: &mut monitor::Current,
    revision: Uuid,
    credentials: store::Connection,
) -> Json<Settings> {
    let url = credentials.url.clone();
    let status = current.verified(revision, credentials);
    Json(Settings::saved(url, revision, Some(status)))
}

async fn remove(
    State(app): State<AppState>,
    headers: HeaderMap,
    Query(removal): Query<Removal>,
) -> ApiResult<StatusCode> {
    if removal.revision.is_nil() {
        return Err(ApiError::Status(StatusCode::BAD_REQUEST));
    }
    tokio::spawn(async move {
        let mut current = app.home_assistant.lock().await;
        let tx = admin_write(&app, &headers).await?;
        store::remove(
            tx,
            &app.home_assistant.places,
            app.home_assistant.power_bindings.as_ref(),
            removal.revision,
        )
        .await
        .map_err(write_error("remove Home Assistant settings"))?;
        current.remove();
        Ok(StatusCode::NO_CONTENT)
    })
    .await
    .map_err(internal("apply Home Assistant removal"))?
}

async fn verify_recheck(
    tx: &mut Transaction<'_>,
    current: &monitor::Current,
    saved: &PreparedRecheck,
) -> ApiResult<()> {
    if !current.is_latest(&saved.check) {
        return Err(CONNECTION_CHANGED);
    }
    let revision = store::revision(Read::Transaction(tx))
        .await
        .map_err(internal("verify Home Assistant connection"))?;
    if revision != Some(saved.connection.revision) {
        return Err(CONNECTION_CHANGED);
    }
    Ok(())
}

async fn prepare(app: &AppState, draft: &Draft) -> ApiResult<PreparedConnection> {
    let url = client::workshop_url(&draft.url).ok_or(ApiError::Refused(
        "Enter a Home Assistant HTTP or HTTPS address without credentials, a query, or a fragment.",
    ))?;
    if let Some(token) = &draft.token {
        let token = token.trim();
        if token.is_empty() {
            return Err(ApiError::Refused("Enter a Home Assistant access token."));
        }
        return Ok(PreparedConnection::Draft(store::Connection::manual(
            url,
            token.to_owned(),
        )));
    }
    let mut current = app.home_assistant.lock().await;
    let connection = store::load(&app.pool)
        .await
        .map_err(internal("read Home Assistant connection"))?
        .ok_or(ApiError::Refused(
            "Enter an access token for this Home Assistant address.",
        ))?;
    if connection.credentials.url != url {
        return Err(CONNECTION_CHANGED);
    }
    let check = current.begin_recheck();
    Ok(PreparedConnection::Saved(PreparedRecheck {
        connection,
        check,
    }))
}

fn write_error(what: &'static str) -> impl FnOnce(store::WriteError) -> ApiError {
    move |error| match error {
        store::WriteError::ConnectionChanged => CONNECTION_CHANGED,
        store::WriteError::PowerBound => ApiError::Conflict(
            "Remove printer power bindings before changing or removing the Home Assistant connection.",
        ),
        store::WriteError::UnverifiedPower => {
            ApiError::Unavailable("Printer power bindings could not be verified. Try again.")
        }
        store::WriteError::ClimateBound => ApiError::Conflict(
            "Remove place climate sensor bindings before removing the Home Assistant connection.",
        ),
        store::WriteError::UnverifiedClimate => ApiError::Unavailable(
            "Filament place sensor bindings or readings could not be verified. Try again.",
        ),
        store::WriteError::Database(error) => {
            // Server error text for statements with bound credentials may include row data.
            match error.as_database_error() {
                Some(db) => {
                    ApiError::internal(what, db.code().as_deref().unwrap_or("database error"))
                }
                None => ApiError::internal(what, error),
            }
        }
    }
}

#[derive(Serialize)]
pub(crate) struct Devices {
    source: String,
    source_id: Uuid,
    devices: Vec<devices::Device>,
}

pub(crate) async fn discover(State(app): State<Sensors>) -> ApiResult<Json<Devices>> {
    let saved = app.connection().await?;
    let mut devices = client::discover(&saved.credentials)
        .await
        .map_err(connection_error)?;
    if !app.printers {
        devices.retain_mut(devices::Device::retain_measurements);
    }
    let mut tx = app
        .pool
        .begin()
        .await
        .map_err(internal("hold discovery source"))?;
    if store::current_source(&mut tx, saved.revision)
        .await
        .map_err(internal("verify discovery source"))?
        != Some(saved.source_id)
    {
        return Err(CONNECTION_CHANGED);
    }
    Ok(Json(Devices {
        source: saved.credentials.url,
        source_id: saved.source_id,
        devices,
    }))
}

pub fn connection_error(error: client::Error) -> ApiError {
    match error {
        client::Error::Rejected => ApiError::Refused(error.reason()),
        _ => ApiError::Unavailable(error.reason()),
    }
}
