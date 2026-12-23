//! An explicit state change of the confirmed printer's current, verified power switch.

use std::time::Duration;

use axum::extract::{Json, Path, State, rejection::JsonRejection};
use axum::http::StatusCode;
use prism3d_contracts::host::configuration_v1::SourceId;
use prism3d_home_assistant_protocol::client::{SwitchState, VerifiedSwitch};
use serde::Deserialize;
use sqlx::{PgPool, Postgres, Transaction};
use tokio::time::{Instant, sleep_until, timeout, timeout_at};
use uuid::Uuid;

use super::store;
use crate::PowerSource;
use crate::app::AppState;
use crate::error::{ApiError, ApiResult, internal};
use crate::permissions::Action;

const SETUP_WAIT: Duration = Duration::from_secs(8);
const SETUP_TIMEOUT: ApiError =
    ApiError::Unavailable("Could not verify the current power setup in time. Try again.");
const BINDING_CHANGED: ApiError = ApiError::CodedConflict {
    code: "home_assistant_power_binding_changed",
    reason: "This power binding or Home Assistant connection changed. Refresh before trying again.",
};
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
    headers: axum::http::HeaderMap,
    body: Result<Json<Request>, JsonRejection>,
) -> ApiResult<StatusCode> {
    let Json(request) = body.map_err(request_error)?;
    let (saved, mut target) = preflight(&app, printer_id, request.revision).await?;

    let source = saved.version.source;
    let (_authority, _credentials, mut tx) = timeout(SETUP_WAIT, async {
        // Recheck Admin after the provider preflight. The shared lock order
        // (Host authorization, Host source, Machines outlet and binding) lets
        // source changes and binding changes wait without a reverse dependency.
        let authority = app
            .recheck(&headers, Action::Administer)
            .await
            .map_err(internal("verify power access"))?
            .ok_or(ApiError::Status(StatusCode::FORBIDDEN))?;
        let credentials = saved
            .connection
            .hold_credentials()
            .await
            .map_err(internal("verify current Home Assistant credentials"))?
            .ok_or(BINDING_CHANGED)?;
        let tx = exclusive_outlet(&app.pool, source, target.entity_id(), printer_id).await?;
        Ok((authority, credentials, tx))
    })
    .await
    .map_err(|_elapsed| SETUP_TIMEOUT)??;

    let dispatch_by = Instant::now() + SETUP_WAIT;
    timeout_at(dispatch_by, async {
        if !store::lock_binding(&mut tx, printer_id, request.revision, source)
            .await
            .map_err(internal("check current printer power binding"))?
        {
            return Err(BINDING_CHANGED);
        }
        // The device registry can change while waiting for the local locks.
        // Reverify ownership on this authenticated socket immediately before send.
        if !target.verify_owner().await.or(Err(VERIFY_FAILED))? {
            return Err(SWITCH_UNAVAILABLE);
        }
        Ok(())
    })
    .await
    .map_err(|_elapsed| SETUP_TIMEOUT)??;

    let sent = tokio::select! {
        biased;
        () = sleep_until(dispatch_by) => return Err(COMMAND_UNCONFIRMED),
        result = target.dispatch(request.state) => result.map_err(|_home_assistant_error| COMMAND_UNCONFIRMED)?,
    };
    sent.confirm()
        .await
        .map_err(|_home_assistant_error| COMMAND_UNCONFIRMED)?;
    // All guards hold through acknowledgement and release on cancellation.
    Ok(StatusCode::NO_CONTENT)
}

async fn preflight(
    app: &AppState,
    printer_id: Uuid,
    revision: Uuid,
) -> ApiResult<(PowerSource, VerifiedSwitch)> {
    let (saved, binding) = timeout(SETUP_WAIT, async {
        let saved = app
            .power_provider
            .load()
            .await
            .map_err(internal("read Home Assistant connection"))?
            .ok_or(BINDING_CHANGED)?;
        let binding =
            store::switch_at_revision(&app.pool, printer_id, revision, saved.version.source)
                .await
                .map_err(internal("read printer power binding"))?
                .ok_or(BINDING_CHANGED)?;
        Ok((saved, binding))
    })
    .await
    .map_err(|_elapsed| SETUP_TIMEOUT)??;
    let entity = binding.plug_state.ok_or(ApiError::Conflict(
        "This printer has no linked Home Assistant power switch.",
    ))?;
    let target = VerifiedSwitch::find(&saved, &binding.device_id, entity)
        .await
        .or(Err(VERIFY_FAILED))?
        .ok_or(SWITCH_UNAVAILABLE)?;
    Ok((saved, target))
}

async fn exclusive_outlet(
    pool: &PgPool,
    source: SourceId,
    entity_id: &str,
    printer_id: Uuid,
) -> ApiResult<Transaction<'static, Postgres>> {
    let mut tx = store::begin_guarded(pool)
        .await
        .map_err(internal("start power switch check"))?;
    store::lock_outlet(&mut tx, source, entity_id)
        .await
        .map_err(internal("lock power switch ownership"))?;
    if store::has_other_owner(&mut tx, source, entity_id, printer_id)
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
