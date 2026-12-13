//! An explicit state change of the confirmed printer's current, verified power switch.

use std::time::Duration;

use axum::extract::{Json, Path, State, rejection::JsonRejection};
use axum::http::StatusCode;
use serde::Deserialize;
use sqlx::{PgPool, Postgres, Transaction};
use tokio::time::{Instant, sleep_until, timeout, timeout_at};
use uuid::Uuid;

use super::store;
use crate::app::AppState;
use crate::error::{ApiError, ApiResult, internal};
use crate::home_assistant::client::{SwitchState, VerifiedSwitch};
use crate::home_assistant::store::{self as connection_store, SavedConnection};
use crate::printers::PowerOffRefusal;

const SETUP_WAIT: Duration = Duration::from_secs(8);
const SETUP_TIMEOUT: ApiError =
    ApiError::Unavailable("Could not verify the current power setup in time. Try again.");
const BINDING_CHANGED: ApiError = ApiError::CodedConflict {
    code: "home_assistant_power_binding_changed",
    reason: "This power binding or Home Assistant connection changed. Refresh before trying again.",
};
const PRINTER_UNAVAILABLE: ApiError =
    ApiError::Conflict("Could not verify current printer status. Power was not turned off.");
const SWITCH_UNAVAILABLE: ApiError = ApiError::Conflict(
    "The linked switch is unavailable or no longer belongs to its bound device.",
);
const VERIFY_FAILED: ApiError =
    ApiError::Unavailable("Home Assistant could not verify the linked switch.");
const COMMAND_UNCONFIRMED: ApiError = ApiError::Unavailable(
    "Home Assistant did not confirm the command. Check the switch state before trying again.",
);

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
    let (saved, mut target) = preflight(&app.pool, printer_id, request.revision).await?;
    let mut tx = timeout(
        SETUP_WAIT,
        exclusive_outlet(
            &app.pool,
            &saved.credentials.url,
            target.entity_id(),
            printer_id,
        ),
    )
    .await
    .map_err(|_| SETUP_TIMEOUT)??;
    // Ask the session before taking row locks: its poll can need to write the printer row.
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
    let (dispatch_by, setup_timeout) = match &proof {
        Some(proof) => (proof.valid_until(), PRINTER_UNAVAILABLE),
        None => (Instant::now() + SETUP_WAIT, SETUP_TIMEOUT),
    };

    timeout_at(dispatch_by, async {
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
        if !target.verify_owner().await.map_err(|_| VERIFY_FAILED)? {
            return Err(SWITCH_UNAVAILABLE);
        }
        Ok(())
    })
    .await
    .map_err(|_| setup_timeout)??;
    if proof.as_ref().is_some_and(|proof| !proof.is_fresh()) {
        return Err(PRINTER_UNAVAILABLE);
    }

    let sent = tokio::select! {
        biased;
        () = sleep_until(dispatch_by) => return Err(COMMAND_UNCONFIRMED),
        result = target.dispatch(request.state) => result.map_err(|_| COMMAND_UNCONFIRMED)?,
    };
    sent.confirm().await.map_err(|_| COMMAND_UNCONFIRMED)?;
    // Both the session lease and the read-only DB transaction also release on cancellation.
    Ok(StatusCode::NO_CONTENT)
}

async fn preflight(
    pool: &PgPool,
    printer_id: Uuid,
    revision: Uuid,
) -> ApiResult<(SavedConnection, VerifiedSwitch)> {
    let (saved, binding) = timeout(SETUP_WAIT, async {
        let saved = connection_store::load(pool)
            .await
            .map_err(internal("read Home Assistant connection"))?
            .ok_or(BINDING_CHANGED)?;
        let binding = store::switch_at_revision(pool, printer_id, revision, &saved.credentials.url)
            .await
            .map_err(internal("read printer power binding"))?
            .ok_or(BINDING_CHANGED)?;
        Ok((saved, binding))
    })
    .await
    .map_err(|_| SETUP_TIMEOUT)??;
    let entity = binding.plug_state.ok_or(ApiError::Conflict(
        "This printer has no linked Home Assistant power switch.",
    ))?;
    let target = VerifiedSwitch::find(&saved.credentials, &binding.device_id, entity)
        .await
        .map_err(|_| VERIFY_FAILED)?
        .ok_or(SWITCH_UNAVAILABLE)?;
    Ok((saved, target))
}

async fn exclusive_outlet(
    pool: &PgPool,
    url: &str,
    entity_id: &str,
    printer_id: Uuid,
) -> ApiResult<Transaction<'static, Postgres>> {
    let mut tx = store::begin_guarded(pool)
        .await
        .map_err(internal("start power switch check"))?;
    store::lock_outlet(&mut tx, url, entity_id)
        .await
        .map_err(internal("lock power switch ownership"))?;
    if store::has_other_owner(&mut tx, url, entity_id, printer_id)
        .await
        .map_err(internal("check power switch ownership"))?
    {
        return Err(ApiError::Conflict(
            "This power switch is linked to more than one printer. It can show readings but cannot be controlled here.",
        ));
    }
    Ok(tx)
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
        PowerOffRefusal::MotionUnverified => ApiError::CodedConflict {
            code: "printer_power_off_motion_unverified",
            reason: "Prism3D can’t verify when Bambu manual motion has stopped. Use the printer’s own power controls.",
        },
        PowerOffRefusal::Unavailable => PRINTER_UNAVAILABLE,
        PowerOffRefusal::Busy => ApiError::Conflict(
            "The printer is not idle. Finish or stop its current operation before turning off power.",
        ),
        PowerOffRefusal::Heating => ApiError::Conflict(
            "A printer heater is on or a nozzle is still hot. Switch the heaters off and let every nozzle cool below 50 °C.",
        ),
    }
}
