//! Translates PrusaLink's `/api/v1/status` into the protocol-neutral status.

use serde_json::Value;

use crate::printers::errors::Raised;
use crate::printers::status::Details;
use crate::printers::status::NozzleInfo;
use crate::printers::status::Position;
use crate::printers::status::PrinterStatus;
use crate::printers::status::Readings;
use crate::printers::status::Slot;
use crate::printers::status::Toolhead;

/// PrusaLink's printer states, in the job-state words the rest of Prism3D uses.
/// ATTENTION means the printer stopped to wait for a person, such as at a filament runout.
fn job_state(state: &str) -> &'static str {
    match state {
        "PRINTING" => "printing",
        "PAUSED" | "ATTENTION" => "paused",
        "FINISHED" => "complete",
        "STOPPED" => "cancelled",
        "ERROR" => "error",
        _ => "standby",
    }
}

pub fn parse_status(status: &Value, job_name: Option<String>) -> PrinterStatus {
    let printer = status.get("printer").unwrap_or(&Value::Null);
    let job = status.get("job");
    let number = |value: Option<&Value>, key: &str| {
        value
            .and_then(|value| value.get(key))
            .and_then(Value::as_f64)
    };
    let nozzle = number(Some(printer), "temp_nozzle");
    let external = external_spool();
    PrinterStatus {
        state: "connected".to_string(),
        errors: errors(printer.get("state").and_then(Value::as_str)),
        job_state: printer
            .get("state")
            .and_then(Value::as_str)
            .map(|state| job_state(state).to_string()),
        job_name,
        job_id: job
            .and_then(|job| job.get("id"))
            .and_then(Value::as_u64)
            .map(|id| id.to_string()),
        job_progress: number(job, "progress").map(|percent| percent / 100.0),
        print_duration: number(job, "time_printing"),
        filament_flowed: false,
        remaining_seconds: number(job, "time_remaining"),
        readings: Some(Readings {
            hardware: None,
            snapmaker_hardware: None,
            nozzle,
            bed: number(Some(printer), "temp_bed"),
            chamber: None,
            bed_target: number(Some(printer), "target_bed"),
            chamber_target: None,
            toolheads: vec![Toolhead {
                label: "T1".to_string(),
                temperature: nozzle,
                target: number(Some(printer), "target_nozzle"),
                active: false,
                nozzle: None,
            }],
            slots: Some(vec![external.clone()]),
            positions: Some(vec![Position {
                holder: "external".to_string(),
                label: Some("External".to_string()),
                position: 1,
                slot: external,
                ..Position::default()
            }]),
            feeds: Vec::new(),
            drying: Vec::new(),
            light: None,
            details: Details::default(),
        }),
    }
}

/// A Prusa printer is fed from a spool outside it, and PrusaLink does not say which filament, or
/// whether any: the holder is empty until you assign a spool to it.
fn external_spool() -> Slot {
    Slot {
        index: 1,
        loaded: false,
        holder: Some("external".to_string()),
        external: true,
        unreported: true,
        ..Slot::default()
    }
}

/// PrusaLink says that the printer is waiting for a person or has stopped on an error, but not
/// why, so these are the general messages, without a code.
fn errors(state: Option<&str>) -> Vec<Raised> {
    match state {
        Some("ATTENTION") => vec![Raised::new("printer.needs_person")],
        Some("ERROR") => vec![Raised::new("printer.failed")],
        _ => Vec::new(),
    }
}

/// The nozzle from `/api/v1/info`: its diameter, which every PrusaLink printer reports.
pub fn nozzle(info: &Value) -> NozzleInfo {
    NozzleInfo {
        diameter: info
            .get("nozzle_diameter")
            .and_then(Value::as_f64)
            .filter(|mm| *mm > 0.0),
        ..NozzleInfo::default()
    }
}

/// The name a person recognizes: the long file name when the printer reports one.
pub fn job_name(job: &Value) -> Option<String> {
    let file = job.get("file")?;
    file.get("display_name")
        .or_else(|| file.get("name"))
        .and_then(Value::as_str)
        .map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_ambiguous_or_missing_serial_is_not_hardware() {
        use crate::printers::reported_hardware as hardware;
        let serial = "CZPX0422X003XC01234";
        let matching = serde_json::json!({"serial": serial, "serial_number": serial});
        assert!(hardware(&matching).is_some());
        for info in [
            serde_json::json!({"serial": serial, "serial_number": "CZPX0422X003XC01235"}),
            serde_json::json!({"serial_number": 12345678}),
            serde_json::json!({"hostname": serial}),
        ] {
            assert_eq!(hardware(&info), None);
        }
    }

    #[test]
    fn a_printing_core_one_reports_its_job_and_temperatures() {
        let status = serde_json::json!({
            "job": {"id": 420, "progress": 42.0, "time_remaining": 520, "time_printing": 526},
            "printer": {"state": "PRINTING", "temp_nozzle": 214.9, "target_nozzle": 215.0, "temp_bed": 59.5, "target_bed": 60.0}
        });
        let parsed = parse_status(&status, Some("Spice_Harvester_0.3mm_PLA.gcode".to_string()));
        assert_eq!(parsed.job_state.as_deref(), Some("printing"));
        assert_eq!(parsed.job_id.as_deref(), Some("420"));
        assert_eq!(parsed.job_progress, Some(0.42));
        assert_eq!(parsed.print_duration, Some(526.0));
        assert_eq!(parsed.remaining_seconds, Some(520.0));
        let readings = parsed.readings.unwrap();
        assert_eq!(readings.nozzle, Some(214.9));
        assert_eq!(readings.bed, Some(59.5));
        assert_eq!(readings.toolheads.len(), 1);
        assert_eq!(readings.light, None);
        let slots = readings.slots.unwrap();
        assert_eq!(slots.len(), 1);
        assert!(slots[0].external && !slots[0].loaded && slots[0].material.is_none());
        assert!(slots[0].unreported);
        assert_eq!(slots[0].holder.as_deref(), Some("external"));
        let positions = readings.positions.unwrap();
        assert_eq!(positions.len(), 1);
        assert_eq!(positions[0].label.as_deref(), Some("External"));
    }

    #[test]
    fn a_printer_waiting_for_a_person_or_stopped_on_an_error_raises_a_general_message() {
        let raised = |state: &str| {
            let status = serde_json::json!({"printer": {"state": state}});
            let errors = parse_status(&status, None).errors;
            errors
                .into_iter()
                .map(|error| error.message)
                .collect::<Vec<_>>()
        };
        assert_eq!(raised("ATTENTION"), ["printer.needs_person"]);
        assert_eq!(raised("ERROR"), ["printer.failed"]);
        assert!(raised("PRINTING").is_empty());
    }

    #[test]
    fn printer_states_map_to_job_states() {
        for (prusa, ours) in [
            ("IDLE", "standby"),
            ("READY", "standby"),
            ("BUSY", "standby"),
            ("PRINTING", "printing"),
            ("PAUSED", "paused"),
            ("ATTENTION", "paused"),
            ("FINISHED", "complete"),
            ("STOPPED", "cancelled"),
            ("ERROR", "error"),
        ] {
            assert_eq!(job_state(prusa), ours, "{prusa}");
        }
    }

    #[test]
    fn the_job_name_prefers_the_long_file_name() {
        let long = serde_json::json!({"file": {"name": "SPICE~1.GCO", "display_name": "Spice_Harvester.gcode"}});
        let short = serde_json::json!({"file": {"name": "SPICE~1.GCO"}});
        assert_eq!(job_name(&long).as_deref(), Some("Spice_Harvester.gcode"));
        assert_eq!(job_name(&short).as_deref(), Some("SPICE~1.GCO"));
        assert_eq!(job_name(&serde_json::json!({})), None);
    }
}
