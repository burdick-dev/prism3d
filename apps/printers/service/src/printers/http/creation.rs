//! PrusaLink setup from a private printer needs stronger evidence than
//! standalone setup. Both create the same ordinary workshop session.

#[cfg(test)]
mod tests;

use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde_json::json;
use sqlx::{Postgres, Transaction};

use super::{AppState, NewPrinter, Protocol, Target, inputs, models, store};
use crate::error::{ApiError, ApiResult, internal};
use crate::printers::{protocol::ProbeError, prusalink};

pub(super) fn watch(
    state: &AppState,
    connection: store::Connection,
    verified: Option<[u8; 32]>,
) -> Response {
    let id = connection.id;
    state.sessions.material_changed();
    state
        .sessions
        .watch(state.http.clone(), state.pool.clone(), connection, verified);
    (StatusCode::CREATED, Json(json!({ "id": id }))).into_response()
}

impl<'a> NewPrinter<'a> {
    pub fn prusalink(
        address: &'a str,
        token: &'a str,
        model: &str,
        name: &'a str,
        location: Option<&'a str>,
    ) -> ApiResult<Self> {
        let model = models::find(model.trim())
            .filter(|model| model.protocol == Protocol::PrusaLink)
            .ok_or(ApiError::Refused("Choose a PrusaLink printer model."))?;
        let secret = inputs::entered(Some(token))
            .filter(|s| !s.chars().any(char::is_control))
            .ok_or(ApiError::Refused("Enter the PrusaLink API key."))?;
        let name = inputs::entered(Some(name))
            .filter(|s| s.chars().count() <= 256 && !s.chars().any(char::is_control))
            .ok_or(ApiError::Refused(
                "Choose a workshop name of 1 to 256 characters.",
            ))?;
        let location = inputs::entered(location);
        if location.is_some_and(|s| s.chars().count() > 80 || s.chars().any(char::is_control)) {
            return Err(ApiError::Refused(
                "Choose a location of at most 80 characters.",
            ));
        }
        Ok(Self {
            name,
            location,
            camera_rotation: None,
            target: Target {
                address,
                secret: Some(secret),
                // Persist Digest mode so polls and controls use the same
                // transport policy as the original verification.
                username: Some(prusalink::DIGEST_USER),
                serial: None,
            },
            model,
        })
    }

    pub async fn verify_prusalink(&self) -> ApiResult<[u8; 32]> {
        let hardware = prusalink::verify_hardware(self.target)
            .await
            .map_err(|failure| match failure {
                ProbeError::BadToken | ProbeError::NeedsToken => ApiError::Upstream {
                    code: "prusalink_auth",
                    reason: "PrusaLink rejected the API key. Check the key and try again.",
                },
                _ => ApiError::Upstream {
                    code: "prusalink_unavailable",
                    reason: "Could not read PrusaLink status. Check the address and try again.",
                },
            })?;
        hardware.ok_or(ApiError::CodedConflict {
            code: "prusa_local_identity_missing",
            reason: "PrusaLink did not provide a verified serial number. Check its API key and firmware.",
        })
    }

    /// Called under the session configuration lock after all network checks.
    pub async fn save_shared(
        &self,
        runtime: &crate::Runtime,
        tx: Transaction<'_, Postgres>,
        hardware: [u8; 32],
    ) -> ApiResult {
        self.save_prusalink(&runtime.0, tx, Some(hardware), None)
            .await
    }

    pub(crate) async fn save_prusalink(
        &self,
        state: &AppState,
        mut tx: Transaction<'_, Postgres>,
        hardware: Option<[u8; 32]>,
        camera: Option<inputs::CameraEdit>,
    ) -> ApiResult {
        if let Some(id) =
            store::prusalink_match(&mut tx, self.target.address, hardware, None).await?
        {
            return Ok(Json(json!({ "id": id })).into_response());
        }
        let connection = self
            .insert(&mut *tx, None, hardware)
            .await
            .map_err(internal("insert PrusaLink printer"))?;
        if let Some(change) = camera {
            store::save_camera(&mut tx, connection.id, change).await?;
        }
        tx.commit()
            .await
            .map_err(internal("commit PrusaLink printer"))?;
        Ok(watch(state, connection, hardware))
    }
}
