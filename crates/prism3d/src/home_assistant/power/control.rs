//! An explicit state change of the confirmed printer's current, verified power switch.

use std::time::Duration;

use axum::extract::{Json, Path, State, rejection::JsonRejection};
use axum::http::StatusCode;
use serde::Deserialize;
use tokio::time::timeout;
use uuid::Uuid;

use super::store;
use crate::app::AppState;
use crate::error::{ApiError, ApiResult, internal};
use crate::home_assistant::client::{SwitchState, VerifiedSwitch};
use crate::home_assistant::store as connection_store;
use crate::printers::PowerOffRefusal;

const BINDING_CHANGED: ApiError = ApiError::CodedConflict {
    code: "home_assistant_power_binding_changed",
    reason: "This power binding or Home Assistant connection changed. Refresh before trying again.",
};
const PRINTER_UNAVAILABLE: ApiError =
    ApiError::Conflict("Could not verify current printer status. Power was not turned off.");

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Request {
    state: SwitchState,
    revision: Uuid,
}

pub(super) async fn switch(
    State(app): State<AppState>,
    Path(printer_id): Path<Uuid>,
    body: Result<Json<Request>, JsonRejection>,
) -> ApiResult<StatusCode> {
    let Json(request) = body.map_err(request_error)?;
    let saved = connection_store::load(&app.pool)
        .await
        .map_err(internal("read Home Assistant connection"))?
        .ok_or(BINDING_CHANGED)?;
    let binding = store::switch_at_revision(
        &app.pool,
        printer_id,
        request.revision,
        &saved.credentials.url,
    )
    .await
    .map_err(internal("read printer power binding"))?
    .ok_or(BINDING_CHANGED)?;
    let entity = binding.plug_state.ok_or(ApiError::Conflict(
        "This printer has no linked Home Assistant power switch.",
    ))?;
    let target = VerifiedSwitch::find(&saved.credentials, &binding.device_id, entity)
        .await
        .map_err(|_| ApiError::Unavailable("Home Assistant could not verify the linked switch."))?
        .ok_or(ApiError::Conflict(
            "The linked switch is unavailable or no longer belongs to its bound device.",
        ))?;

    let tx = timeout(Duration::from_secs(8), async {
        let proof = if request.state == SwitchState::Off {
            Some(
                app.sessions
                    .check_power_off(printer_id)
                    .await
                    .map_err(printer_refusal)?,
            )
        } else {
            None
        };
        let mut tx = app
            .pool
            .begin()
            .await
            .map_err(internal("lock printer power binding"))?;
        if let Some(proof) = &proof
            && !proof
                .lock_current(&mut tx)
                .await
                .map_err(internal("check current printer connection"))?
        {
            return Err(PRINTER_UNAVAILABLE);
        }
        if !store::lock_binding(&mut tx, printer_id, request.revision, &saved)
            .await
            .map_err(internal("check current printer power binding"))?
        {
            return Err(BINDING_CHANGED);
        }
        if proof.is_some_and(|proof| !proof.is_fresh()) {
            return Err(PRINTER_UNAVAILABLE);
        }
        Ok(tx)
    })
    .await
    .map_err(|_| {
        ApiError::Unavailable("Could not verify the current power setup in time. Try again.")
    })??;
    target.set(request.state).await.map_err(|_| ApiError::Unavailable(
        "Home Assistant did not confirm the command. Check the switch state before trying again.",
    ))?;
    // The transaction only read/locked rows. The accepted provider command cannot be undone.
    let _ = tx.rollback().await;
    Ok(StatusCode::NO_CONTENT)
}

fn request_error(error: JsonRejection) -> ApiError {
    match error {
        JsonRejection::JsonDataError(_) => {
            ApiError::Refused("Send a state of on or off and the current power binding revision.")
        }
        other => ApiError::Status(other.status()),
    }
}

fn printer_refusal(refusal: PowerOffRefusal) -> ApiError {
    match refusal {
        PowerOffRefusal::Unavailable => PRINTER_UNAVAILABLE,
        PowerOffRefusal::Busy => ApiError::Conflict(
            "The printer is not idle. Finish or stop its current operation before turning off power.",
        ),
        PowerOffRefusal::Heating => ApiError::Conflict(
            "A printer heater is on or a nozzle is still hot. Switch the heaters off and let every nozzle cool below 50 °C.",
        ),
    }
}
