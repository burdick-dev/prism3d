//! Read-only setup checks, and the decision every final printer save makes from its own probe.

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{inputs, store};
use crate::BambuTrust;
use crate::app::AppState;
use crate::error::{ApiError, ApiResult, internal};
use crate::printers::bambu;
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
        .map_err(|_invalid| ApiError::Refused("address"))?;
    check(
        Target {
            address: &address,
            username: None,
            serial: inputs::entered(body.serial.as_deref()),
            secret: inputs::entered(body.token.as_deref()),
        },
        state.sessions.bambu_trust(),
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
        .map_err(|_invalid| ApiError::Refused("address"))?;
    let token = edit_token(
        &existing,
        &address,
        body.token.as_deref(),
        body.forget_token,
    )?;
    let serial = inputs::edited_serial(body.serial.as_deref(), &existing.serial);
    check(
        Target {
            address: &address,
            username: existing.username.as_deref(),
            serial: serial.as_deref(),
            secret: token.as_deref(),
        },
        state.sessions.bambu_trust(),
    )
    .await
}

/// The edit handler preserves the stored address for equivalent PrusaLink origins.
/// Never carry a saved Bambu code or PrusaLink key to a different address.
pub(super) fn edit_token(
    existing: &store::Connection,
    address: &str,
    token: Option<&str>,
    forget: bool,
) -> ApiResult<Option<String>> {
    if existing.protocol == Protocol::Bambu && address != existing.address {
        return inputs::entered(token)
            .map(|code| Some(code.to_owned()))
            .ok_or(ApiError::Refused("new_bambu_access_code"));
    }
    if existing.protocol == Protocol::PrusaLink
        && address != existing.address
        && existing.token.is_some()
        && !forget
        && inputs::entered(token).is_none()
    {
        return Err(ApiError::Refused("new_prusalink_key"));
    }
    Ok(inputs::edited_token(token, forget, &existing.token))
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

async fn check(target: Target<'_>, trust: &BambuTrust) -> ApiResult<Json<Checked>> {
    let developer_mode = bambu::probe(target, trust).await.map_err(refused)?;
    Ok(Json(Checked { developer_mode }))
}

pub(super) struct PermissionChange {
    /// Withdrawal keeps the last observation; a successful probe replaces it.
    pub(super) mode: Option<DeveloperMode>,
    pub(super) manual: bool,
}

/// Verify changed credentials for any protocol and decide whether to update Bambu consent.
pub(super) async fn edit_permission(
    state: &AppState,
    connection: &store::Connection,
    reconnect: bool,
    choice: Option<BambuControls>,
    seen_revision: Option<Uuid>,
) -> ApiResult<Option<PermissionChange>> {
    let choice = choice.filter(|_| connection.protocol == Protocol::Bambu);
    match (reconnect, choice) {
        (false, None) => return Ok(None),
        // A person can withdraw consent even when the saved printer isn't responding.
        (false, Some(BambuControls::MonitoringOnly)) => {
            return Ok(Some(PermissionChange {
                mode: None,
                manual: false,
            }));
        }
        _ => {}
    }
    let Some((mode, controls)) =
        verify_save(state, connection.protocol, connection.target(), choice)
            .await
            .map_err(|error| match error {
                ApiError::Refused("token" | "token_refused")
                    if connection.protocol == Protocol::PrusaLink && connection.token.is_none() =>
                {
                    ApiError::Refused("prusalink_key_required")
                }
                other => other,
            })?
    else {
        return Ok(None);
    };
    let manual = controls == BambuControls::Manual;
    if manual && seen_revision.is_none() {
        // A blank access code keeps the saved one; bind consent to the connection the editor saw.
        return Err(ApiError::Conflict("printer_changed"));
    }
    Ok(Some(PermissionChange {
        mode: Some(mode),
        manual,
    }))
}

pub(super) async fn verify_save(
    state: &AppState,
    protocol: Protocol,
    target: Target<'_>,
    choice: Option<BambuControls>,
) -> ApiResult<Option<(DeveloperMode, BambuControls)>> {
    protocol
        .probe(&state.http, target, state.sessions.bambu_trust())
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
        ProbeError::BambuCertificate => "bambu_certificate",
        ProbeError::NeedsSerial => "serial",
        ProbeError::DeveloperModeOff => "developer_mode",
        ProbeError::DeveloperModeUnverified => "developer_mode_unverified",
        ProbeError::Silent => "silent",
    })
}
