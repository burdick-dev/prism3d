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

const CONNECTION_CHANGED: ApiError = ApiError::Conflict(
    "The saved Home Assistant connection changed. Reload settings and try again.",
);

async fn show(State(app): State<AppState>) -> ApiResult<Json<Settings>> {
    let url = store::url(&app.pool)
        .await
        .map_err(internal("read Home Assistant settings"))?;
    Ok(Json(Settings::from_url(url)))
}

async fn test(State(app): State<AppState>, Json(draft): Json<Draft>) -> ApiResult<StatusCode> {
    authenticate(&app, &draft).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn save(State(app): State<AppState>, Json(draft): Json<Draft>) -> ApiResult<Json<Settings>> {
    let connection = authenticate(&app, &draft).await?;
    if draft.token.is_some() {
        store::save(&app.pool, &connection)
            .await
            .map_err(|error| match error {
                store::SaveError::PowerBound => ApiError::Conflict(
                    "Remove printer power bindings before changing the Home Assistant address.",
                ),
                store::SaveError::Database(error) => {
                    ApiError::internal("save Home Assistant settings", error)
                }
            })?;
    }
    Ok(Json(Settings::from_url(Some(connection.url))))
}

async fn authenticate(app: &AppState, draft: &Draft) -> ApiResult<store::Connection> {
    let connection = prepare(app, draft).await?;
    client::check(&connection).await.map_err(connection_error)?;
    if draft.token.is_none() {
        let current = store::is_current(&app.pool, &connection)
            .await
            .map_err(internal("verify Home Assistant connection"))?;
        if !current {
            return Err(CONNECTION_CHANGED);
        }
    }
    Ok(connection)
}

async fn prepare(app: &AppState, draft: &Draft) -> ApiResult<store::Connection> {
    let url = client::workshop_url(&draft.url).ok_or(ApiError::Refused(
        "Enter a Home Assistant HTTP or HTTPS address without credentials, a query, or a fragment.",
    ))?;
    if let Some(token) = &draft.token {
        let token = token.trim();
        if token.is_empty() {
            return Err(ApiError::Refused("Enter a Home Assistant access token."));
        }
        return Ok(store::Connection {
            url,
            access_token: token.to_owned(),
        });
    }
    let saved = store::load(&app.pool)
        .await
        .map_err(internal("read Home Assistant connection"))?
        .ok_or(ApiError::Refused(
            "Enter an access token for this Home Assistant address.",
        ))?;
    if saved.url != url {
        return Err(CONNECTION_CHANGED);
    }
    Ok(saved)
}

#[derive(Serialize)]
struct Devices {
    source: String,
    devices: Vec<devices::Device>,
}

async fn discover(State(app): State<AppState>) -> ApiResult<Json<Devices>> {
    let connection = store::load(&app.pool)
        .await
        .map_err(internal("read Home Assistant connection"))?
        .ok_or(ApiError::Conflict(
            "Connect Home Assistant before choosing a device.",
        ))?;
    let devices = client::discover(&connection)
        .await
        .map_err(connection_error)?;
    Ok(Json(Devices {
        source: connection.url,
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
