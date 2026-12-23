//! The request topic's message for each control, checked against the printer's latest report.

use serde_json::Value;
use serde_json::json;

use super::fans;
use super::motion;
use super::report;
use crate::printers::motion as checks;
use crate::printers::protocol::Control;
use crate::printers::protocol::ControlError;
use crate::printers::protocol::Heater;
use crate::printers::temperatures::idle;

/// The request topic's message for a control. A printer that reports no chamber light has none.
pub(super) fn request(report: &Value, control: Control) -> Result<Value, ControlError> {
    let print =
        |command: &str| json!({"print": {"sequence_id": "0", "command": command, "param": ""}});
    let light = |mode: &str| {
        json!({"system": {
            "sequence_id": "0", "command": "ledctrl", "led_node": "chamber_light", "led_mode": mode,
            "led_on_time": 500, "led_off_time": 500, "loop_times": 0, "interval_time": 0
        }})
    };
    match control {
        Control::Pause => Ok(print("pause")),
        Control::Resume => Ok(print("resume")),
        Control::Stop => Ok(print("stop")),
        Control::LightOn | Control::LightOff
            if report.pointer("/print/lights_report").is_none() =>
        {
            Err(ControlError::Unsupported)
        }
        Control::LightOn => Ok(light("on")),
        Control::LightOff => Ok(light("off")),
        // Checked again against the printer's own latest report, which can be newer than the
        // saved state the request was checked against.
        Control::SetTemperature { .. } if !idle(report::parse(report).job_state.as_deref()) => {
            Err(ControlError::Busy)
        }
        Control::SetTemperature { heater, target } => Ok(temperature(report, heater, target)),
        Control::SetFan { fan, percent } => fans::set_fan(report, &fan, percent),
        Control::SetAirDuct { .. } if !idle(report::parse(report).job_state.as_deref()) => {
            Err(ControlError::Busy)
        }
        Control::SetAirDuct { mode } => fans::set_air_duct(report, mode),
        Control::Jog { axis, distance } => {
            let latest = report::parse(report);
            let motion = latest.readings.and_then(|readings| readings.details.motion);
            checks::check_jog(motion.as_ref(), latest.job_state.as_deref(), axis, distance)
                .map_err(refused)?;
            motion::jog(report, axis, distance)
        }
        Control::Home if !idle(report::parse(report).job_state.as_deref()) => {
            Err(ControlError::Busy)
        }
        Control::Home => Ok(motion::home(report)),
    }
}

/// A move the printer's latest report no longer allows, which can be newer than the saved state
/// the request was checked against.
fn refused(refusal: checks::Refusal) -> ControlError {
    match refusal {
        checks::Refusal::Printing => ControlError::Busy,
        checks::Refusal::Unsupported => ControlError::Unsupported,
        other => ControlError::Motion(other),
    }
}

/// Whether the printer takes `set_bed_temp`: bit 39 of `fun`, as Bambu Studio checks.
const BED_COMMAND: u64 = 1 << 39;

/// A heater's target, sent as Bambu Studio sends it: `M104` for the only nozzle,
/// `set_nozzle_temp` with the extruder's index on a printer with two, `set_bed_temp` where the
/// printer takes it and `M140` otherwise, and `set_ctt` for the chamber.
fn temperature(report: &Value, heater: Heater, target: u16) -> Value {
    let gcode = |line: String| json!({"print": {"sequence_id": "0", "command": "gcode_line", "param": format!("{line}\n")}});
    match heater {
        Heater::Nozzle {
            index,
            several: true,
        } => json!({"print": {
            "sequence_id": "0", "command": "set_nozzle_temp", "extruder_index": index, "target_temp": target
        }}),
        Heater::Nozzle { .. } => gcode(format!("M104 S{target}")),
        Heater::Bed if report::fun(report).is_some_and(|bits| bits & BED_COMMAND != 0) => {
            json!({"print": {
                "sequence_id": "0", "command": "set_bed_temp", "temp": target
            }})
        }
        Heater::Bed => gcode(format!("M140 S{target}")),
        Heater::Chamber => {
            json!({"print": {"sequence_id": "0", "command": "set_ctt", "ctt_val": target}})
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::printers::protocol::Axis;

    #[test]
    fn controls_become_bambu_requests() {
        let with_light =
            json!({"print": {"lights_report": [{"node": "chamber_light", "mode": "off"}]}});
        assert_eq!(
            request(&with_light, Control::Pause).unwrap()["print"]["command"],
            "pause"
        );
        assert_eq!(
            request(&with_light, Control::Stop).unwrap()["print"]["command"],
            "stop"
        );
        assert_eq!(
            request(&with_light, Control::LightOn).unwrap()["system"]["led_mode"],
            "on"
        );
        assert_eq!(
            request(&with_light, Control::LightOff).unwrap()["system"]["led_mode"],
            "off"
        );
        assert_eq!(
            request(&json!({"print": {}}), Control::LightOn),
            Err(ControlError::Unsupported)
        );
        let idle = json!({"print": {"gcode_state": "IDLE"}});
        let set = |report: &Value, heater| {
            request(
                report,
                Control::SetTemperature {
                    heater,
                    target: 220,
                },
            )
            .unwrap()
        };
        let left = set(
            &idle,
            Heater::Nozzle {
                index: 1,
                several: true,
            },
        );
        assert_eq!(
            (
                left["print"]["command"].clone(),
                left["print"]["extruder_index"].clone(),
                left["print"]["target_temp"].clone()
            ),
            (json!("set_nozzle_temp"), json!(1), json!(220))
        );
        assert_eq!(
            set(
                &idle,
                Heater::Nozzle {
                    index: 0,
                    several: false
                }
            )["print"]["param"],
            "M104 S220\n"
        );
        assert_eq!(set(&idle, Heater::Bed)["print"]["param"], "M140 S220\n");
        let takes_bed_command = json!({"print": {"gcode_state": "IDLE", "fun": "8000000000"}});
        assert_eq!(
            set(&takes_bed_command, Heater::Bed)["print"]["command"],
            "set_bed_temp"
        );
        let chamber = set(&idle, Heater::Chamber);
        assert_eq!(
            (
                chamber["print"]["command"].clone(),
                chamber["print"]["ctt_val"].clone()
            ),
            (json!("set_ctt"), json!(220))
        );
    }

    #[test]
    fn a_temperature_is_not_sent_once_the_printer_reports_a_job() {
        let control = Control::SetTemperature {
            heater: Heater::Bed,
            target: 60,
        };
        let running = json!({"print": {"gcode_state": "RUNNING", "cooling_fan_speed": "0"}});
        assert_eq!(request(&running, control.clone()), Err(ControlError::Busy));
        assert_eq!(request(&json!({}), control), Err(ControlError::Busy));
    }

    #[test]
    fn the_air_duct_is_not_switched_once_the_printer_reports_a_job_but_a_fan_is_set() {
        let running = json!({"print": {"gcode_state": "RUNNING", "cooling_fan_speed": "0"}});
        assert_eq!(
            request(&running, Control::SetAirDuct { mode: 1 }),
            Err(ControlError::Busy)
        );
        let fan = Control::SetFan {
            fan: "1".to_string(),
            percent: 100,
        };
        assert!(request(&running, fan).is_ok());
    }

    #[test]
    fn a_move_is_checked_again_against_the_printers_latest_report() {
        let jog = |axis, distance| Control::Jog { axis, distance };
        let running = json!({"print": {"gcode_state": "RUNNING", "home_flag": 7}});
        assert_eq!(
            request(&running, jog(Axis::X, 10.0)),
            Err(ControlError::Busy)
        );
        assert_eq!(request(&running, Control::Home), Err(ControlError::Busy));
        let unhomed = json!({"print": {"gcode_state": "IDLE", "home_flag": 0b100}});
        assert_eq!(
            request(&unhomed, jog(Axis::X, 10.0)),
            Err(ControlError::Motion(checks::Refusal::NotHomed))
        );
        assert!(request(&unhomed, jog(Axis::Z, 10.0)).is_ok());
        let cold = json!({"print": {"gcode_state": "IDLE", "nozzle_temper": 25.0}});
        assert_eq!(
            request(&cold, jog(Axis::E, 10.0)),
            Err(ControlError::Motion(checks::Refusal::Cold))
        );
        assert!(request(&cold, Control::Home).is_ok());
    }

    #[test]
    fn a_refused_move_is_the_error_its_reason_names() {
        // Bambu's report always describes motion, so `request` never reaches Unsupported itself.
        assert_eq!(refused(checks::Refusal::Printing), ControlError::Busy);
        assert_eq!(
            refused(checks::Refusal::Unsupported),
            ControlError::Unsupported
        );
        assert_eq!(
            refused(checks::Refusal::Cold),
            ControlError::Motion(checks::Refusal::Cold)
        );
    }
}
