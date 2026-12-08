//! The controls endpoint: what a request asks for, checked against the saved printer, then sent
//! through the printer's session.

use axum::Json;
use axum::extract::Path;
use axum::extract::State;
use axum::http::StatusCode;
use serde::Deserialize;
use uuid::Uuid;

use super::Control;
use super::ControlError;
use super::SendError;
use super::fans;
use super::models;
use super::store;
use super::temperatures;
use crate::app::AppState;
use crate::error::ApiError;
use crate::error::ApiResult;
use crate::error::internal;

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Action {
    Pause,
    Resume,
    Stop,
    LightOn,
    LightOff,
    SetTemperature,
    SetFan,
    SetAirDuct,
}

#[derive(Deserialize)]
pub(super) struct ControlBody {
    control: Action,
    /// For `set_temperature`: a toolhead's label, `bed`, or `chamber`.
    heater: Option<String>,
    /// For `set_temperature`: degrees; 0 turns the heater off.
    target: Option<f64>,
    /// For `set_fan`: the fan's id, as the printer's fans list gives it.
    fan: Option<String>,
    /// For `set_fan`: 0 to 100.
    percent: Option<f64>,
    /// For `set_air_duct`: 0 for cooling, 1 for heating.
    mode: Option<u8>,
}

/// The control a body asks for. A temperature or fan speed is checked against the saved printer
/// first.
async fn requested(state: &AppState, id: Uuid, body: ControlBody) -> ApiResult<Control> {
    let simple = match body.control {
        Action::Pause => Control::Pause,
        Action::Resume => Control::Resume,
        Action::Stop => Control::Stop,
        Action::LightOn => Control::LightOn,
        Action::LightOff => Control::LightOff,
        Action::SetTemperature => {
            let (Some(heater), Some(target)) = (body.heater, body.target) else {
                return Err(ApiError::Refused("heater"));
            };
            let printer = saved(state, id).await?;
            let model = models::resolve(printer.model.as_deref());
            let toolheads = printer.toolheads.map(|json| json.0).unwrap_or_default();
            let bed = printer.bed_temp.is_some();
            return temperatures::check(
                model,
                &toolheads,
                bed,
                printer.job_state.as_deref(),
                &heater,
                target,
            )
            .map_err(|refusal| match refusal {
                temperatures::Refusal::Printing => ApiError::Conflict("printing"),
                temperatures::Refusal::Unknown => ApiError::Refused("heater"),
                temperatures::Refusal::OutOfRange => ApiError::Refused("out_of_range"),
            });
        }
        Action::SetFan => {
            let (Some(fan), Some(percent)) = (body.fan, body.percent) else {
                return Err(ApiError::Refused("fan"));
            };
            let printer = saved(state, id).await?;
            let fans = printer.details.map(|json| json.0.fans).unwrap_or_default();
            return fans::check(&fans, &fan, percent).map_err(fan_refusal);
        }
        Action::SetAirDuct => {
            let mode = body.mode.ok_or(ApiError::Refused("air_duct"))?;
            let printer = saved(state, id).await?;
            let duct = printer.details.and_then(|json| json.0.air_duct);
            return fans::check_air_duct(duct.as_ref(), printer.job_state.as_deref(), mode)
                .map_err(|refusal| match refusal {
                    fans::Refusal::Unknown => ApiError::Refused("air_duct"),
                    other => fan_refusal(other),
                });
        }
    };
    Ok(simple)
}

/// The saved printer a control is checked against.
async fn saved(state: &AppState, id: Uuid) -> ApiResult<store::Printer> {
    store::printer(&state.pool, id)
        .await
        .map_err(internal("printer read"))?
        .ok_or(ApiError::Status(StatusCode::NOT_FOUND))
}

fn fan_refusal(refusal: fans::Refusal) -> ApiError {
    match refusal {
        fans::Refusal::Unknown => ApiError::Refused("fan"),
        fans::Refusal::OutOfRange => ApiError::Refused("out_of_range"),
        fans::Refusal::Printing => ApiError::Conflict("printing"),
    }
}

/// Sends a control through the printer's session and answers once the printer has.
pub(super) async fn send(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Json(body): Json<ControlBody>,
) -> ApiResult<StatusCode> {
    let control = requested(&state, id, body).await?;
    match state.sessions.send(id, control).await {
        Ok(()) => Ok(StatusCode::NO_CONTENT),
        Err(SendError::NotWatched) => Err(ApiError::Status(StatusCode::NOT_FOUND)),
        Err(SendError::Control(ControlError::Refused)) => Err(ApiError::Conflict("refused")),
        Err(SendError::Control(ControlError::Unsupported)) => {
            Err(ApiError::Conflict("unsupported"))
        }
        Err(SendError::Control(ControlError::Busy)) => Err(ApiError::Conflict("printing")),
        Err(SendError::Control(ControlError::Unreachable)) => {
            Err(ApiError::Unavailable("unreachable"))
        }
    }
}
