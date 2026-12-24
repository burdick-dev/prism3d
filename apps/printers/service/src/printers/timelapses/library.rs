//! Workshop clips and capture settings. All routes use equipment administration,
//! including playback; no private account or printer connection is needed here.
mod store;
mod video;

use std::collections::BTreeMap;

use axum::extract::rejection::{JsonRejection, PathRejection};
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{delete, get, put};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use sqlx::types::Json as StoredJson;
use uuid::Uuid;

use crate::app::AppState;
use crate::error::{ApiError, ApiResult, internal};

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/printers/timelapses", get(list))
        .route("/api/printers/timelapses/settings", put(save))
        .route("/api/printers/timelapses/{id}/video", get(video::read))
        .route("/api/printers/timelapses/{id}", delete(remove))
}

#[derive(Serialize)]
struct Library {
    printers: Vec<Printer>,
    clips: Vec<Clip>,
}

#[derive(Serialize, sqlx::FromRow)]
struct Printer {
    id: Uuid,
    name: String,
    bambu: bool,
    mode: String,
}

#[derive(Serialize, sqlx::FromRow)]
struct Clip {
    id: Uuid,
    revision: Uuid,
    incomplete: bool,
    printer_id: Uuid,
    printer_name: String,
    name: String,
    kind: String,
    created_at: f64,
    layers: Option<i32>,
    duration: Option<f64>,
    state: String,
    error: Option<String>,
    choices: StoredJson<Vec<serde_json::Value>>,
    render: Option<StoredJson<serde_json::Value>>,
}

async fn list(State(state): State<AppState>) -> ApiResult<Json<Library>> {
    store::library(&state.pool)
        .await
        .map(Json)
        .map_err(internal("list timelapses"))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Settings {
    printers: Vec<Setting>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Setting {
    id: Uuid,
    mode: String,
    expected: String,
}

impl Settings {
    fn validate(self) -> ApiResult<BTreeMap<Uuid, Setting>> {
        if self.printers.is_empty() {
            return Err(ApiError::Refused("printers"));
        }
        let mut modes = BTreeMap::new();
        for printer in self.printers {
            if !matches!(printer.mode.as_str(), "off" | "layers" | "bambu") {
                return Err(ApiError::Refused("mode"));
            }
            if modes.insert(printer.id, printer).is_some() {
                return Err(ApiError::Refused("duplicate_printer"));
            }
        }
        Ok(modes)
    }
}

async fn save(
    State(state): State<AppState>,
    headers: HeaderMap,
    request: Result<Json<Settings>, JsonRejection>,
) -> ApiResult<StatusCode> {
    let Json(input) = request.map_err(|error| match error.status() {
        StatusCode::UNPROCESSABLE_ENTITY => ApiError::Refused("printers"),
        status => ApiError::Status(status),
    })?;
    let modes = input.validate()?;
    let ids: Vec<_> = modes.keys().copied().collect();
    let (mut tx, _grant) = state.admin_write(&headers).await?;
    let saved = store::lock_printers(&mut tx, &ids)
        .await
        .map_err(internal("check timelapse printers"))?;
    if saved.len() != ids.len() {
        return Err(ApiError::Refused("printer_not_found"));
    }
    for (id, bambu, mode) in saved {
        if !bambu && modes[&id].mode == "bambu" {
            return Err(ApiError::Refused("bambu_only"));
        }
        if mode != modes[&id].expected {
            return Err(ApiError::Conflict("mode_changed"));
        }
    }
    let values: Vec<_> = modes.into_values().map(|item| item.mode).collect();
    store::save(&mut tx, &ids, &values)
        .await
        .map_err(internal("save timelapse settings"))?;
    tx.commit()
        .await
        .map_err(internal("commit timelapse settings"))?;
    Ok(StatusCode::NO_CONTENT)
}

fn clip_id(path: Result<Path<Uuid>, PathRejection>) -> ApiResult<Uuid> {
    path.map(|Path(id)| id)
        .map_err(|error| ApiError::Status(error.status()))
}

async fn remove(
    State(state): State<AppState>,
    headers: HeaderMap,
    path: Result<Path<Uuid>, PathRejection>,
) -> ApiResult<StatusCode> {
    let id = clip_id(path)?;
    let (tx, _grant) = state.admin_write(&headers).await?;
    match store::remove(tx, id)
        .await
        .map_err(internal("delete timelapse"))?
    {
        store::Removal::Missing => Err(ApiError::Status(StatusCode::NOT_FOUND)),
        store::Removal::Busy => Err(ApiError::Conflict("timelapse_busy")),
        store::Removal::Deleted => Ok(StatusCode::NO_CONTENT),
    }
}
