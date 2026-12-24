//! Workshop admins issue read-only grants. Only the creation response
//! carries the bearer secret; neither a list entry nor a grant can expose it.
mod store;

use axum::extract::rejection::{JsonRejection, PathRejection};
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{delete, get};
use axum::{Json, Router};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::app::AppState;
use crate::database::Pool;
use crate::error::{ApiError, ApiResult, internal};
use crate::printers::store::printer;

pub(in crate::printers) fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/printers/overlay-tokens", get(list).post(create))
        .route("/api/printers/overlay-tokens/{id}", delete(revoke))
}

#[derive(sqlx::FromRow)]
pub(super) struct Grant {
    pub id: Uuid,
    pub printer_id: Uuid,
    #[sqlx(json)]
    pub fields: Vec<String>,
    pub video_key: Option<Vec<u8>>,
    pub expires_at: f64,
}

fn token_hash(secret: &str) -> [u8; 32] {
    Sha256::digest(secret.as_bytes()).into()
}

pub(super) async fn lookup(pool: &Pool, secret: &str) -> ApiResult<Grant> {
    store::lookup(pool, &token_hash(secret))
        .await
        .map_err(internal("look up overlay token"))?
        .ok_or(ApiError::Status(StatusCode::UNAUTHORIZED))
}

#[derive(Serialize, sqlx::FromRow)]
struct Summary {
    id: Uuid,
    printer_id: Uuid,
    label: String,
    #[sqlx(json)]
    fields: Vec<String>,
    video: bool,
    expires_at: f64,
    revoked: bool,
}

#[derive(Serialize)]
struct List {
    tokens: Vec<Summary>,
}

async fn list(State(state): State<AppState>) -> ApiResult<Json<List>> {
    let tokens = store::list(&state.pool)
        .await
        .map_err(internal("list overlay tokens"))?;
    Ok(Json(List { tokens }))
}

const FIELDS: &[&str] = &[
    "name", "model", "status", "file", "progress", "layers", "left", "nozzle", "bed", "chamber",
];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Create {
    printer_id: Uuid,
    revision: [Uuid; 4],
    label: String,
    fields: Vec<String>,
    video: bool,
    lifetime_hours: i32,
}

impl Create {
    fn validate(&self) -> ApiResult<()> {
        if !(1..=60).contains(&self.label.trim().chars().count())
            || self.label.chars().any(char::is_control)
        {
            return Err(ApiError::Refused("label"));
        }
        if !matches!(self.lifetime_hours, 1 | 24 | 720 | 8760) {
            return Err(ApiError::Refused("lifetime_hours"));
        }
        self.validate_scope()
    }

    fn validate_scope(&self) -> ApiResult<()> {
        if !self.video && self.fields.is_empty() {
            return Err(ApiError::Refused("fields"));
        }
        for (index, field) in self.fields.iter().enumerate() {
            if !FIELDS.contains(&field.as_str()) || self.fields[..index].contains(field) {
                return Err(ApiError::Refused("fields"));
            }
        }
        Ok(())
    }
}

#[derive(Serialize)]
struct Created {
    id: Uuid,
    token: String,
}

async fn create(
    State(state): State<AppState>,
    headers: HeaderMap,
    request: Result<Json<Create>, JsonRejection>,
) -> ApiResult<(StatusCode, Json<Created>)> {
    let Json(input) = request.map_err(|error| ApiError::Status(error.status()))?;
    input.validate()?;
    // Capture the shared binding before resolving the camera. The insert
    // rechecks it so a concurrent edit cannot transfer a grant to a new printer.
    let saved_printer = printer(&state.pool, input.printer_id)
        .await
        .map_err(internal("read overlay printer"))?
        .ok_or(ApiError::Status(StatusCode::NOT_FOUND))?;
    if saved_printer.overlay_revision != input.revision {
        return Err(ApiError::Conflict("printer_changed"));
    }
    let id = Uuid::new_v4();
    let video_key = if input.video {
        let key = super::video_key(&state, input.printer_id, id).await?;
        Some(key.ok_or(ApiError::Refused("video"))?)
    } else {
        None
    };
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(internal("generate overlay token"))?;
    let token = URL_SAFE_NO_PAD.encode(bytes);
    let (mut tx, _grant) = state.admin_write(&headers).await?;
    let saved = store::insert(
        &mut tx,
        id,
        &input,
        super::overlay::selection_revision(&saved_printer),
        &token_hash(&token),
        video_key.as_ref().map(|key| &key[..]),
    )
    .await
    .map_err(internal("create overlay token"))?;
    if !saved {
        return Err(ApiError::Conflict("printer_changed"));
    }
    tx.commit()
        .await
        .map_err(internal("commit overlay token"))?;
    Ok((StatusCode::CREATED, Json(Created { id, token })))
}

async fn revoke(
    State(state): State<AppState>,
    headers: HeaderMap,
    path: Result<Path<Uuid>, PathRejection>,
) -> ApiResult<StatusCode> {
    let Path(id) = path.map_err(|error| ApiError::Status(error.status()))?;
    let (mut tx, _grant) = state.admin_write(&headers).await?;
    if !store::revoke(&mut tx, id)
        .await
        .map_err(internal("revoke overlay token"))?
    {
        return Err(ApiError::Status(StatusCode::NOT_FOUND));
    }
    tx.commit()
        .await
        .map_err(internal("commit overlay revocation"))?;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests;
