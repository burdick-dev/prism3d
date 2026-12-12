//! Bambu Lab printers over their local MQTT broker. The printer must be in LAN Only mode with
//! Developer Mode on; it is reached with its address, serial number, and LAN access code.

mod ams;
mod archive;
mod device;
mod errors;
mod fans;
mod ftps;
mod heaters;
mod link;
mod motion;
mod nozzle;
mod plate_image;
mod positions;
mod report;
mod stage;

#[cfg(test)]
pub(crate) use report::parse as parse_report;
pub(super) mod tls;

use std::time::Duration;

use serde_json::Value;
use serde_json::json;

use self::link::Link;
use self::link::LinkError;
use super::motion as checks;
use super::protocol::Control;
use super::protocol::ControlError;
use super::protocol::Heater;
use super::protocol::ProbeError;
use super::protocol::Target;
use super::status::PrinterStatus;
use super::temperatures::idle;
use crate::printers::pictures::Image;

/// How long a new connection waits for the printer's full report.
const FIRST_REPORT: Duration = Duration::from_secs(10);

/// A host, or a host and port. Bambu's MQTT broker has no path or scheme to give.
pub fn normalize_address(input: &str) -> Result<String, &'static str> {
    let host = input.trim().trim_end_matches('/');
    if host.is_empty() {
        return Err("address is required");
    }
    if host.contains("://") || host.contains(['/', ' ', '@', '?', '#', '\\']) {
        return Err("address must be the printer's host");
    }
    if link::split_port(host).1.is_none() {
        return Err("port must be a number");
    }
    Ok(host.to_string())
}

/// Connects, waits for a full report, and checks Developer Mode, before anything is saved.
pub async fn probe(target: Target<'_>) -> Result<(), ProbeError> {
    let link = open(target).await?;
    let report = link.report(FIRST_REPORT).await.ok_or(ProbeError::Silent)?;
    if !report::developer_mode(&report) {
        return Err(ProbeError::DeveloperModeOff);
    }
    Ok(())
}

async fn open(target: Target<'_>) -> Result<Link, ProbeError> {
    let serial = target.serial.ok_or(ProbeError::NeedsSerial)?;
    let code = target.secret.ok_or(ProbeError::NeedsToken)?;
    Link::open(target.address, serial, code)
        .await
        .map_err(|error| match error {
            LinkError::Refused => ProbeError::BadToken,
            LinkError::Unreachable => ProbeError::Unreachable,
        })
}

pub(super) async fn check_power_off(target: Target<'_>) -> Result<(), super::power_off::Refusal> {
    use super::power_off::{Refusal, check};
    // A normal poll may reuse a merged MQTT report from much earlier. Ask for a full report
    // on a new link rather than treating a live socket as a fresh status report.
    let link = open(target).await.map_err(|_| Refusal::Unavailable)?;
    let fresh = link
        .report(FIRST_REPORT)
        .await
        .filter(|_| link.is_alive())
        .ok_or(Refusal::Unavailable)?;
    match fresh.pointer("/print/gcode_state").and_then(Value::as_str) {
        Some("IDLE" | "FINISH" | "FAILED") => {}
        Some("RUNNING" | "PAUSE" | "PREPARE" | "SLICING") => return Err(Refusal::Busy),
        _ => return Err(Refusal::Unavailable),
    }
    let status = report::parse(&fresh);
    let readings = status.readings.ok_or(Refusal::Unavailable)?;
    // The normal dashboard can omit partial extruder entries. Do not use such
    // a report to clear the printer for power-off.
    if fresh
        .pointer("/print/device/extruder/info")
        .and_then(Value::as_array)
        .is_some_and(|extruders| {
            !extruders.is_empty() && extruders.len() != readings.toolheads.len()
        })
    {
        return Err(Refusal::Unavailable);
    }
    check(status.job_state.as_deref(), &readings)
}

/// A session's connection to one printer, opened on first use and again after it drops.
pub struct Live {
    link: Option<Link>,
    files_port: u16,
}

impl Default for Live {
    fn default() -> Self {
        Self {
            link: None,
            files_port: ftps::PORT,
        }
    }
}

impl Live {
    /// Reaches the printer's files on `port` rather than 990, as a test's fake printer serves them.
    pub fn reach_files_on(&mut self, port: u16) {
        self.files_port = port;
    }

    /// The slicer's plate image for `job`, from the job's 3MF on the printer.
    pub async fn plate_image(&mut self, target: Target<'_>, job: &str) -> Option<Image> {
        let report = self.link(target).await?.report(FIRST_REPORT).await?;
        plate_image::plate_image(&report, target, self.files_port, job).await
    }

    async fn link(&mut self, target: Target<'_>) -> Option<&Link> {
        if !self.link.as_ref().is_some_and(Link::is_alive) {
            self.link = open(target).await.ok();
        }
        self.link.as_ref()
    }

    pub async fn status(&mut self, target: Target<'_>) -> Result<PrinterStatus, ()> {
        let link = self.link(target).await.ok_or(())?;
        let report = link.report(FIRST_REPORT).await.ok_or(())?;
        Ok(report::parse(&report))
    }

    pub async fn control(
        &mut self,
        target: Target<'_>,
        control: Control,
    ) -> Result<(), ControlError> {
        let link = self.link(target).await.ok_or(ControlError::Unreachable)?;
        let report = link
            .report(FIRST_REPORT)
            .await
            .ok_or(ControlError::Unreachable)?;
        let request = request(&report, control)?;
        link.send(request)
            .await
            .map_err(|()| ControlError::Unreachable)
    }
}

/// The request topic's message for a control. A printer that reports no chamber light has none.
fn request(report: &Value, control: Control) -> Result<Value, ControlError> {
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
    fn an_address_is_a_host_and_optional_port() {
        assert_eq!(normalize_address(" 192.168.1.60 ").unwrap(), "192.168.1.60");
        assert_eq!(
            normalize_address("x1c.local:8883").unwrap(),
            "x1c.local:8883"
        );
        assert!(normalize_address("mqtts://x1c.local").is_err());
        assert!(normalize_address("x1c.local:1883x").is_err());
        assert!(normalize_address("x1c.local:").is_err());
        assert!(normalize_address("").is_err());
    }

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
}
