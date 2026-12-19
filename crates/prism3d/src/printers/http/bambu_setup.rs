//! Read-only setup checks, and the decision every final printer save makes from its own probe.

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{inputs, store};
use crate::app::AppState;
use crate::error::{ApiError, ApiResult, internal};
use crate::printers::protocol::{BambuControls, DeveloperMode, ProbeError, Protocol, Target};

#[derive(Deserialize)]
pub(super) struct Draft {
    address: Option<String>,
    serial: Option<String>,
    token: Option<String>,
    connection_revision: Option<Uuid>,
    #[serde(default)]
    forget_token: bool,
}

#[derive(Serialize)]
pub(super) struct Checked {
    developer_mode: DeveloperMode,
}

pub(super) async fn add_check(
    State(state): State<AppState>,
    Json(body): Json<Draft>,
) -> ApiResult<Json<Checked>> {
    let address = Protocol::Bambu
        .normalize_address(body.address.as_deref().unwrap_or_default())
        .map_err(|_| ApiError::Refused("address"))?;
    check(
        &state,
        Target {
            address: &address,
            username: None,
            serial: inputs::entered(body.serial.as_deref()),
            secret: inputs::entered(body.token.as_deref()),
        },
    )
    .await
}

pub(super) async fn edit_check(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Json(body): Json<Draft>,
) -> ApiResult<Json<Checked>> {
    let existing = store::connection(&state.pool, id)
        .await
        .map_err(internal("printer lookup"))?
        .filter(|connection| connection.protocol == Protocol::Bambu)
        .ok_or(ApiError::Status(StatusCode::NOT_FOUND))?;
    check_revision(&existing, body.connection_revision)?;
    let address = Protocol::Bambu
        .normalize_address(body.address.as_deref().unwrap_or(&existing.address))
        .map_err(|_| ApiError::Refused("address"))?;
    let token = inputs::edited_token(body.token.as_deref(), body.forget_token, &existing.token);
    let serial = inputs::edited_serial(body.serial.as_deref(), &existing.serial);
    check(
        &state,
        Target {
            address: &address,
            username: existing.username.as_deref(),
            serial: serial.as_deref(),
            secret: token.as_deref(),
        },
    )
    .await
}

pub(super) fn check_revision(
    existing: &store::Connection,
    revision: Option<Uuid>,
) -> ApiResult<()> {
    if existing.protocol == Protocol::Bambu
        && revision.is_some_and(|seen| seen != existing.revision)
    {
        return Err(ApiError::Conflict("printer_changed"));
    }
    Ok(())
}

async fn check(state: &AppState, target: Target<'_>) -> ApiResult<Json<Checked>> {
    let developer_mode = Protocol::Bambu
        .probe(&state.http, target)
        .await
        .map_err(refused)?
        .expect("Bambu probes always classify Developer Mode");
    Ok(Json(Checked { developer_mode }))
}

pub(super) async fn verify_save(
    state: &AppState,
    protocol: Protocol,
    target: Target<'_>,
    choice: Option<BambuControls>,
) -> ApiResult<Option<(DeveloperMode, BambuControls)>> {
    protocol
        .probe(&state.http, target)
        .await
        .map_err(refused)?
        .map(|mode| BambuControls::for_setup(mode, choice).map(|controls| (mode, controls)))
        .transpose()
        .map_err(refused)
}

fn refused(error: ProbeError) -> ApiError {
    ApiError::Refused(match error {
        ProbeError::NeedsToken => "token",
        ProbeError::BadToken => "token_refused",
        ProbeError::Unreachable => "unreachable",
        ProbeError::NeedsSerial => "serial",
        ProbeError::DeveloperModeOff => "developer_mode",
        ProbeError::DeveloperModeUnverified => "developer_mode_unverified",
        ProbeError::Silent => "silent",
    })
}
