//! The workshop API for testing, saving, and using the Home Assistant connection.

use axum::Router;
use axum::extract::{Json, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use serde::{Deserialize, Serialize};

use super::{client, devices, store};
use crate::app::AppState;
use crate::error::{ApiError, ApiResult, internal};

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/settings/home-assistant", get(show).put(save))
        .route("/api/settings/home-assistant/test", post(test))
        .route("/api/settings/home-assistant/devices", get(discover))
        .merge(super::power::routes())
}

#[derive(Serialize)]
struct Settings {
    url: Option<String>,
    token_saved: bool,
}

impl Settings {
    fn from_url(url: Option<String>) -> Self {
        Self {
            token_saved: url.is_some(),
            url,
        }
    }
}

#[derive(Deserialize)]
struct Draft {
    url: String,
    token: Option<String>,
}

const CONNECTION_CHANGED: ApiError = ApiError::CodedConflict {
    code: "home_assistant_connection_changed",
    reason: "The saved Home Assistant connection changed. Reload settings and try again.",
};

enum PreparedConnection {
    Draft(store::Connection),
    Saved(store::SavedConnection),
}

impl PreparedConnection {
    fn credentials(&self) -> &store::Connection {
        match self {
            Self::Draft(credentials) => credentials,
            Self::Saved(saved) => &saved.credentials,
        }
    }
}

async fn show(State(app): State<AppState>) -> ApiResult<Json<Settings>> {
    let url = store::url(&app.pool)
        .await
        .map_err(internal("read Home Assistant settings"))?;
    Ok(Json(Settings::from_url(url)))
}

async fn test(State(app): State<AppState>, Json(draft): Json<Draft>) -> ApiResult<StatusCode> {
    let prepared = prepare(&app, &draft).await?;
    authenticate(&app, &prepared).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn save(State(app): State<AppState>, Json(draft): Json<Draft>) -> ApiResult<Json<Settings>> {
    let prepared = prepare(&app, &draft).await?;
    // Capture the revision before contacting Home Assistant, without holding a lock.
    let revision = if matches!(&prepared, PreparedConnection::Draft(_)) {
        store::revision(&app.pool)
            .await
            .map_err(internal("read Home Assistant settings revision"))?
    } else {
        None
    };
    authenticate(&app, &prepared).await?;
    if let PreparedConnection::Draft(connection) = &prepared {
        store::save(&app.pool, connection, revision)
            .await
            .map_err(|error| match error {
                store::SaveError::ConnectionChanged => CONNECTION_CHANGED,
                store::SaveError::PowerBound => ApiError::Conflict(
                    "Remove printer power bindings before changing the Home Assistant address.",
                ),
                store::SaveError::Database(error) => {
                    credential_database_error("save Home Assistant settings", error)
                }
            })?;
    }
    Ok(Json(Settings::from_url(Some(
        prepared.credentials().url.clone(),
    ))))
}

async fn authenticate(app: &AppState, prepared: &PreparedConnection) -> ApiResult<()> {
    let result = client::check(prepared.credentials()).await;
    // A rejected saved token may already have been replaced. Check the saved pair
    // before answering with the result of authenticating those credentials.
    if let PreparedConnection::Saved(saved) = prepared {
        let current = store::is_current(&app.pool, saved).await.map_err(|error| {
            credential_database_error("verify Home Assistant connection", error)
        })?;
        if !current {
            return Err(CONNECTION_CHANGED);
        }
    }
    result.map_err(connection_error)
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
        return Ok(PreparedConnection::Draft(store::Connection {
            url,
            access_token: token.to_owned(),
        }));
    }
    let saved = store::load(&app.pool)
        .await
        .map_err(internal("read Home Assistant connection"))?
        .ok_or(ApiError::Refused(
            "Enter an access token for this Home Assistant address.",
        ))?;
    if saved.credentials.url != url {
        return Err(CONNECTION_CHANGED);
    }
    Ok(PreparedConnection::Saved(saved))
}

fn credential_database_error(what: &'static str, error: sqlx::Error) -> ApiError {
    // Server error text for statements with bound credentials may include row data.
    match error.as_database_error() {
        Some(db) => ApiError::internal(what, db.code().as_deref().unwrap_or("database error")),
        None => ApiError::internal(what, error),
    }
}

#[derive(Serialize)]
struct Devices {
    source: String,
    source_id: uuid::Uuid,
    devices: Vec<devices::Device>,
}

async fn discover(State(app): State<AppState>) -> ApiResult<Json<Devices>> {
    let saved = store::load(&app.pool)
        .await
        .map_err(internal("read Home Assistant connection"))?
        .ok_or(ApiError::Conflict(
            "Connect Home Assistant before choosing a device.",
        ))?;
    let devices = client::discover(&saved.credentials)
        .await
        .map_err(connection_error)?;
    Ok(Json(Devices {
        source: saved.credentials.url,
        source_id: saved.source_id,
        devices,
    }))
}

pub(super) fn connection_error(error: client::Error) -> ApiError {
    match error {
        client::Error::Rejected => ApiError::Refused("Home Assistant rejected the access token."),
        client::Error::Unreachable => ApiError::Unavailable("Home Assistant could not be reached."),
        client::Error::UnexpectedReply => {
            ApiError::Unavailable("Home Assistant could not provide the requested data.")
        }
    }
}
