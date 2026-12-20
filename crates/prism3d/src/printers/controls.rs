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
use super::errors;
use super::fans;
use super::models;
use super::motion;
use super::protocol::Axis;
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
    Jog,
    Home,
}

#[derive(Deserialize)]
pub(super) struct ControlBody {
    control: Action,
    /// Only an explicit false can rely on manual consent. Older clients omitted this field
    /// for both user actions and background camera lighting.
    automatic: Option<bool>,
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
    /// For `jog`: `x`, `y`, `z`, or `e`.
    axis: Option<String>,
    /// For `jog`: millimeters, negative to move back or retract.
    distance: Option<f64>,
}

/// The control a body asks for. A temperature, fan speed, air duct mode, or move is checked
/// against the saved printer first.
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
            return set_temperature(state, id, &heater, target).await;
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
        Action::Jog => {
            let axis = body
                .axis
                .as_deref()
                .and_then(axis)
                .ok_or(ApiError::Refused("axis"))?;
            let distance = body.distance.ok_or(ApiError::Refused("out_of_range"))?;
            let printer = saved(state, id).await?;
            let motion = printer.details.and_then(|json| json.0.motion);
            return motion::check_jog(
                motion.as_ref(),
                printer.job_state.as_deref(),
                axis,
                distance,
            )
            .map_err(motion_refusal);
        }
        Action::Home => {
            let printer = saved(state, id).await?;
            let motion = printer.details.and_then(|json| json.0.motion);
            return motion::check_home(motion.as_ref(), printer.job_state.as_deref())
                .map_err(motion_refusal);
        }
    };
    Ok(simple)
}

/// A temperature for `heater`, checked against the saved printer. A heater the printer reports a
/// fault on can only be turned off.
async fn set_temperature(
    state: &AppState,
    id: Uuid,
    heater: &str,
    target: f64,
) -> ApiResult<Control> {
    let printer = saved(state, id).await?;
    let model = models::resolve(printer.model.as_deref());
    let toolheads = printer.toolheads.map(|json| json.0).unwrap_or_default();
    let bed = printer.bed_temp.is_some();
    let raised = printer.errors.map(|json| json.0).unwrap_or_default();
    let fault = errors::shown(&raised, printer.job_state.as_deref())
        .iter()
        .any(|error| {
            error.place == errors::Place::Heater && error.heater.as_deref() == Some(heater)
        });
    temperatures::check(
        model,
        &toolheads,
        bed,
        printer.job_state.as_deref(),
        heater,
        target,
    )
    .and_then(|control| temperatures::off_only(control, fault))
    .map_err(|refusal| match refusal {
        temperatures::Refusal::Printing => ApiError::Conflict("printing"),
        temperatures::Refusal::Unknown => ApiError::Refused("heater"),
        temperatures::Refusal::OutOfRange => ApiError::Refused("out_of_range"),
        temperatures::Refusal::Fault => ApiError::Refused("heater_fault"),
    })
}

fn axis(name: &str) -> Option<Axis> {
    match name {
        "x" => Some(Axis::X),
        "y" => Some(Axis::Y),
        "z" => Some(Axis::Z),
        "e" => Some(Axis::E),
        _ => None,
    }
}

fn motion_refusal(refusal: motion::Refusal) -> ApiError {
    match refusal {
        motion::Refusal::Unsupported => ApiError::Refused("jog"),
        motion::Refusal::OutOfRange => ApiError::Refused("out_of_range"),
        motion::Refusal::Printing => ApiError::Conflict("printing"),
        motion::Refusal::NotHomed => ApiError::Conflict("not_homed"),
        motion::Refusal::Cold => ApiError::Conflict("cold"),
    }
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
    headers: axum::http::HeaderMap,
    Json(body): Json<ControlBody>,
) -> ApiResult<StatusCode> {
    // Even if the last observed job just ended, a delayed transport command
    // must never interrupt the next externally started job.
    let transport = matches!(body.control, Action::Pause | Action::Resume | Action::Stop);
    let automatic = body.automatic;
    let control = requested(&state, id, body).await?;
    let _guard = if transport {
        crate::permissions::begin(&state, &headers, crate::permissions::Action::Administer).await?
    } else {
        super::operation(&state, &headers, id).await?
    };
    let sent = if automatic == Some(false) {
        state.sessions.send(id, control).await
    } else {
        state.sessions.send_automatic(id, control).await
    };
    match sent {
        Ok(()) => Ok(StatusCode::NO_CONTENT),
        Err(SendError::NotWatched) => Err(ApiError::Status(StatusCode::NOT_FOUND)),
        Err(SendError::Control(ControlError::Refused)) => Err(ApiError::Conflict("refused")),
        Err(SendError::Control(ControlError::Unsupported)) => {
            Err(ApiError::Conflict("unsupported"))
        }
        Err(SendError::Control(ControlError::Busy)) => Err(ApiError::Conflict("printing")),
        Err(SendError::Control(ControlError::Motion(refusal))) => Err(motion_refusal(refusal)),
        Err(SendError::Control(ControlError::BambuMonitoringOnly)) => {
            Err(ApiError::Conflict("bambu_controls"))
        }
        Err(SendError::Control(ControlError::BambuAutomatic)) => {
            Err(ApiError::Conflict("bambu_automatic"))
        }
        Err(SendError::Control(ControlError::BambuCertificate)) => {
            Err(ApiError::Unavailable("bambu_certificate"))
        }
        Err(SendError::Control(ControlError::Unreachable)) => {
            Err(ApiError::Unavailable("unreachable"))
        }
    }
}
