//! Sends the controls: pause, resume, and stop through Moonraker's print API, and the chamber
//! light, heaters, and fans through Klipper's G-code.

use serde_json::Value;

use super::details::GENERIC_FAN;
use super::readings::light_object;
use super::request;
use super::with_key;
use crate::printers::protocol::Axis;
use crate::printers::protocol::Control;
use crate::printers::protocol::ControlError;
use crate::printers::protocol::Heater;
use crate::printers::protocol::JobScope;
use crate::printers::temperatures::idle;

pub async fn control(
    http: &reqwest::Client,
    address: &str,
    token: Option<&str>,
    control: Control,
    scope: JobScope,
) -> Result<(), ControlError> {
    let url = match control {
        Control::Pause => format!("{address}/printer/print/pause"),
        Control::Resume => format!("{address}/printer/print/resume"),
        Control::Stop => format!("{address}/printer/print/cancel"),
        Control::SetTemperature { heater, target } => {
            ensure_idle(http, address, token).await?;
            let script = set_temperature(heater, target)?;
            format!(
                "{address}/printer/gcode/script?script={}",
                urlencoding::encode(&script)
            )
        }
        Control::SetAirDuct { .. } => return Err(ControlError::Unsupported),
        Control::Jog { .. } => {
            ensure_idle(http, address, token).await?;
            let moved = post(http, &script(address, &motion(&control)), token).await;
            // Klipper stops a script at its first error, so a refused move leaves the printer
            // in relative mode until its saved state is restored on its own.
            if moved == Err(ControlError::Refused) {
                let _ = post(http, &script(address, RESTORE), token).await;
            }
            return moved;
        }
        Control::Home => {
            ensure_idle(http, address, token).await?;
            script(address, &motion(&control))
        }
        Control::SetFan { ref fan, percent } => {
            let script = set_fan(fan, percent)?;
            check_scope(http, address, token, scope).await?;
            format!(
                "{address}/printer/gcode/script?script={}",
                urlencoding::encode(&script)
            )
        }
        Control::LightOn | Control::LightOff => {
            let light = find_light(http, address, token).await?;
            check_scope(http, address, token, scope).await?;
            let script = set_light(&light, control == Control::LightOn);
            format!(
                "{address}/printer/gcode/script?script={}",
                urlencoding::encode(&script)
            )
        }
    };
    post(http, &url, token).await
}

fn script(address: &str, script: &str) -> String {
    format!(
        "{address}/printer/gcode/script?script={}",
        urlencoding::encode(script)
    )
}

/// Sends a control. Moonraker answers a G-code error with a 400.
async fn post(http: &reqwest::Client, url: &str, token: Option<&str>) -> Result<(), ControlError> {
    let response = with_key(http.post(url), token)
        .send()
        .await
        .map_err(|_transport| ControlError::Unreachable)?;
    match response.status().as_u16() {
        200..=299 => Ok(()),
        400..=499 => Err(ControlError::Refused),
        _ => Err(ControlError::Unreachable),
    }
}

/// Puts back the G-code state a jog saved.
const RESTORE: &str = "RESTORE_GCODE_STATE NAME=prism3d_jog";

/// Unlike a heater, a fan or light may be used during a job by an authorized operator.
async fn check_scope(
    http: &reqwest::Client,
    address: &str,
    token: Option<&str>,
    scope: JobScope,
) -> Result<(), ControlError> {
    if scope == JobScope::Any {
        return Ok(());
    }
    let report = print_stats(http, address, token).await?;
    match report
        .pointer("/result/status/print_stats/state")
        .and_then(Value::as_str)
    {
        Some("standby" | "complete" | "cancelled" | "error") => Ok(()),
        _ => Err(ControlError::Forbidden),
    }
}

async fn print_stats(
    http: &reqwest::Client,
    address: &str,
    token: Option<&str>,
) -> Result<Value, ControlError> {
    let url = format!("{address}/printer/objects/query?print_stats");
    request(http, &url, token)
        .send()
        .await
        .map_err(|_transport| ControlError::Unreachable)?
        .json()
        .await
        .map_err(|_unreadable| ControlError::Unreachable)
}

async fn ensure_idle(
    http: &reqwest::Client,
    address: &str,
    token: Option<&str>,
) -> Result<(), ControlError> {
    let body = print_stats(http, address, token).await?;
    let state = body
        .pointer("/result/status/print_stats/state")
        .and_then(Value::as_str);
    if idle(state) {
        Ok(())
    } else {
        Err(ControlError::Busy)
    }
}

async fn find_light(
    http: &reqwest::Client,
    address: &str,
    token: Option<&str>,
) -> Result<String, ControlError> {
    let listed: Value = request(http, &format!("{address}/printer/objects/list"), token)
        .send()
        .await
        .map_err(|_transport| ControlError::Unreachable)?
        .json()
        .await
        .map_err(|_unreadable| ControlError::Unreachable)?;
    let objects: Vec<&str> = listed
        .pointer("/result/objects")
        .and_then(Value::as_array)
        .ok_or(ControlError::Unreachable)?
        .iter()
        .filter_map(Value::as_str)
        .collect();
    let light = light_object(&objects).ok_or(ControlError::Unsupported)?;
    // Klipper names the object "led cavity_led"; SET_LED wants only "cavity_led".
    let (_, name) = light.split_once(' ').ok_or(ControlError::Unsupported)?;
    Ok(name.to_string())
}

/// A relative move, keeping the printer's own G-code state as it was, or `G28`. Klipper refuses
/// a move of an axis it has not homed, one past its limits, and extruding below its minimum
/// temperature, and the refusal reaches the card.
fn motion(control: &Control) -> String {
    let Control::Jog { axis, distance } = *control else {
        return "G28".to_string();
    };
    let feed = match axis {
        Axis::X | Axis::Y => 6000,
        Axis::Z => 600,
        Axis::E => 300,
    };
    let axis = axis.gcode();
    format!("SAVE_GCODE_STATE NAME=prism3d_jog\nG91\nG1 {axis}{distance} F{feed}\n{RESTORE}")
}

/// Every channel at full or at zero, so it works for white, RGB, and RGBW lights alike.
fn set_light(name: &str, on: bool) -> String {
    let level = if on { 1 } else { 0 };
    format!("SET_LED LED={name} RED={level} GREEN={level} BLUE={level} WHITE={level}")
}

/// Klipper's command for a heater's target. Extruders are `extruder`, `extruder1`, and so on.
fn set_temperature(heater: Heater, target: u16) -> Result<String, ControlError> {
    let name = match heater {
        Heater::Nozzle { index: 0, .. } => "extruder".to_string(),
        Heater::Nozzle { index, .. } => format!("extruder{index}"),
        Heater::Bed => "heater_bed".to_string(),
        Heater::Chamber => return Err(ControlError::Unsupported),
    };
    Ok(format!(
        "SET_HEATER_TEMPERATURE HEATER={name} TARGET={target}"
    ))
}

/// A `fan_generic`'s name, when it can go into `SET_FAN_SPEED` without carrying more G-code:
/// letters, digits, `_`, `-`, and `.`.
pub(super) fn settable_name(fan: &str) -> Option<&str> {
    fan.strip_prefix(GENERIC_FAN).filter(|name| {
        !name.is_empty()
            && name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
    })
}

/// Klipper's command for a fan's speed: `M106` for the part fan (`fan`), and `SET_FAN_SPEED`
/// for a `fan_generic`. A name that could carry more G-code is refused.
fn set_fan(fan: &str, percent: u8) -> Result<String, ControlError> {
    if fan == "fan" {
        let value = (u16::from(percent) * 255 + 50) / 100;
        return Ok(format!("M106 S{value}"));
    }
    let name = settable_name(fan).ok_or(ControlError::Unsupported)?;
    let speed = f64::from(percent) / 100.0;
    Ok(format!("SET_FAN_SPEED FAN={name} SPEED={speed}"))
}

#[cfg(test)]
mod tests {
    use super::motion;
    use super::set_fan;
    use super::set_light;
    use crate::printers::protocol::Axis;
    use crate::printers::protocol::Control;
    use crate::printers::protocol::ControlError;

    #[test]
    fn the_part_fan_is_set_out_of_255_and_a_generic_fan_as_a_fraction() {
        assert_eq!(set_fan("fan", 100), Ok("M106 S255".to_string()));
        assert_eq!(set_fan("fan", 50), Ok("M106 S128".to_string()));
        assert_eq!(set_fan("fan", 0), Ok("M106 S0".to_string()));
        assert_eq!(
            set_fan("fan_generic exhaust_fan", 75),
            Ok("SET_FAN_SPEED FAN=exhaust_fan SPEED=0.75".to_string())
        );
        assert_eq!(
            set_fan("fan_generic cavity", 0),
            Ok("SET_FAN_SPEED FAN=cavity SPEED=0".to_string())
        );
        assert_eq!(
            set_fan("fan_generic exhaust.fan", 100),
            Ok("SET_FAN_SPEED FAN=exhaust.fan SPEED=1".to_string())
        );
    }

    #[test]
    fn a_fan_name_that_could_carry_more_gcode_is_refused() {
        assert_eq!(
            set_fan("fan_generic x\nM112", 50),
            Err(ControlError::Unsupported)
        );
        assert_eq!(
            set_fan("heater_fan hotend", 50),
            Err(ControlError::Unsupported)
        );
        assert_eq!(set_fan("fan_generic ", 50), Err(ControlError::Unsupported));
    }

    #[test]
    fn the_light_is_set_on_every_channel() {
        assert_eq!(
            set_light("cavity_led", true),
            "SET_LED LED=cavity_led RED=1 GREEN=1 BLUE=1 WHITE=1"
        );
        assert_eq!(
            set_light("cavity_led", false),
            "SET_LED LED=cavity_led RED=0 GREEN=0 BLUE=0 WHITE=0"
        );
    }

    #[test]
    fn a_jog_is_one_relative_move_that_restores_the_gcode_state_and_home_is_g28() {
        assert_eq!(
            motion(&Control::Jog {
                axis: Axis::X,
                distance: -10.0
            }),
            "SAVE_GCODE_STATE NAME=prism3d_jog\nG91\nG1 X-10 F6000\nRESTORE_GCODE_STATE NAME=prism3d_jog"
        );
        assert_eq!(
            motion(&Control::Jog {
                axis: Axis::Z,
                distance: 1.0
            }),
            "SAVE_GCODE_STATE NAME=prism3d_jog\nG91\nG1 Z1 F600\nRESTORE_GCODE_STATE NAME=prism3d_jog"
        );
        assert_eq!(
            motion(&Control::Jog {
                axis: Axis::E,
                distance: 50.0
            }),
            "SAVE_GCODE_STATE NAME=prism3d_jog\nG91\nG1 E50 F300\nRESTORE_GCODE_STATE NAME=prism3d_jog"
        );
        assert_eq!(motion(&Control::Home), "G28");
    }
}
