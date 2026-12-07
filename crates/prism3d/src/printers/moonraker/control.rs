//! Sends the simple controls: pause, resume, and stop through Moonraker's print API, and the
//! chamber light through Klipper's `SET_LED`.

use serde_json::Value;

use super::readings::light_object;
use super::request;
use super::with_key;
use crate::printers::protocol::Control;
use crate::printers::protocol::ControlError;
use crate::printers::protocol::Heater;
use crate::printers::temperatures::idle;

pub async fn control(
    http: &reqwest::Client,
    address: &str,
    token: Option<&str>,
    control: Control,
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
        Control::LightOn | Control::LightOff => {
            let light = find_light(http, address, token).await?;
            let script = set_light(&light, control == Control::LightOn);
            format!(
                "{address}/printer/gcode/script?script={}",
                urlencoding::encode(&script)
            )
        }
    };
    let response = with_key(http.post(url), token)
        .send()
        .await
        .map_err(|_| ControlError::Unreachable)?;
    match response.status().as_u16() {
        200..=299 => Ok(()),
        400..=499 => Err(ControlError::Refused),
        _ => Err(ControlError::Unreachable),
    }
}

/// Asks the printer itself whether a job is running, just before a heater is set: the saved
/// state the request was checked against can be up to a poll old.
async fn ensure_idle(
    http: &reqwest::Client,
    address: &str,
    token: Option<&str>,
) -> Result<(), ControlError> {
    let url = format!("{address}/printer/objects/query?print_stats");
    let body: Value = request(http, &url, token)
        .send()
        .await
        .map_err(|_| ControlError::Unreachable)?
        .json()
        .await
        .map_err(|_| ControlError::Unreachable)?;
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
        .map_err(|_| ControlError::Unreachable)?
        .json()
        .await
        .map_err(|_| ControlError::Unreachable)?;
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

#[cfg(test)]
mod tests {
    use super::set_light;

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
}
