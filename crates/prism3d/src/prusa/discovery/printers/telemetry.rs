//! Only these fields from printer_get may reach a private snapshot. Parse
//! independently so a malformed reading doesn't invalidate the status.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::types::chrono::DateTime;

#[derive(Default, Deserialize, PartialEq, Serialize)]
pub(in crate::prusa) struct Telemetry {
    firmware: Option<String>,
    nozzle_diameter_mm: Option<f64>,
    progress_percent: Option<f64>,
    time_remaining_seconds: Option<u64>,
    estimated_end: Option<String>,
    nozzle_temperature_c: Option<f64>,
    nozzle_target_temperature_c: Option<f64>,
    bed_temperature_c: Option<f64>,
    bed_target_temperature_c: Option<f64>,
}

impl Telemetry {
    pub(super) fn read(data: &Value, online: bool, state: Option<&str>) -> Option<Self> {
        let mut readings = Self {
            firmware: super::label(&data["firmware"]),
            nozzle_diameter_mm: data["nozzle_diameter_mm"].as_f64().filter(|d| *d > 0.0),
            ..Self::default()
        };
        let state = state.unwrap_or_default();
        if online && !state.eq_ignore_ascii_case("offline") {
            readings.nozzle_temperature_c = temperature(&data["nozzle_temperature_c"]);
            readings.nozzle_target_temperature_c =
                temperature(&data["nozzle_target_temperature_c"]);
            readings.bed_temperature_c = temperature(&data["bed_temperature_c"]);
            readings.bed_target_temperature_c = temperature(&data["bed_target_temperature_c"]);
            if state.eq_ignore_ascii_case("printing") || state.eq_ignore_ascii_case("paused") {
                readings.progress_percent = data["progress_percent"]
                    .as_f64()
                    .filter(|p| (0.0..=100.0).contains(p));
                readings.time_remaining_seconds = data["time_remaining_seconds"].as_u64();
                readings.estimated_end = estimated_end(&data["estimated_end"]);
            }
        }
        (readings != Self::default()).then_some(readings)
    }
}

fn temperature(value: &Value) -> Option<f64> {
    value.as_f64().filter(|t| *t >= -273.15)
}

fn estimated_end(value: &Value) -> Option<String> {
    let timestamp = value.as_str()?;
    // Chrono also accepts a space separator and a Unicode minus sign.
    if timestamp.len() > 64
        || !timestamp.is_ascii()
        || !matches!(timestamp.as_bytes().get(10), Some(b'T' | b't'))
    {
        return None;
    }
    DateTime::parse_from_rfc3339(timestamp).ok()?;
    Some(timestamp.to_owned())
}
