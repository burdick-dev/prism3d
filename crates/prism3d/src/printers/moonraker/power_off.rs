//! The live Klipper evidence needed for manual power-off, beyond dashboard readings.

use serde_json::Value;

use super::readings::{
    extruder_index, list_objects, parse_readings, query_objects, wanted_objects,
};
use crate::printers::power_off::{Refusal, check};
use crate::printers::protocol::Target;

pub(in crate::printers) async fn check_power_off(
    http: &reqwest::Client,
    target: Target<'_>,
) -> Result<(), Refusal> {
    let listed = list_objects(http, target.address, target.secret)
        .await
        .ok_or(Refusal::Unavailable)?;
    // Unlike the dashboard, the power-off check cannot skip malformed inventory entries.
    let objects = listed
        .iter()
        .map(Value::as_str)
        .collect::<Option<Vec<_>>>()
        .ok_or(Refusal::Unavailable)?;
    let generic_heaters = objects
        .iter()
        .copied()
        .filter(|name| name.starts_with("heater_generic "));
    let mut wanted = wanted_objects(&objects);
    wanted.push("idle_timeout");
    wanted.extend(generic_heaters.clone());
    let status = query_objects(http, target.address, target.secret, &wanted)
        .await
        .ok_or(Refusal::Unavailable)?;
    // A partial response must not hide a configured nozzle.
    if objects
        .iter()
        .filter(|name| extruder_index(name).is_some())
        .any(|name| status.get(name).is_none())
    {
        return Err(Refusal::Unavailable);
    }
    if status
        .pointer("/virtual_sdcard/is_active")
        .and_then(Value::as_bool)
        == Some(true)
    {
        return Err(Refusal::Busy);
    }
    check_motion(&status)?;
    let job = status.pointer("/print_stats/state").and_then(Value::as_str);
    check(job, &parse_readings(&status))?;
    for heater in generic_heaters {
        let target = status
            .get(heater)
            .and_then(|reading| reading.get("target"))
            .and_then(Value::as_f64)
            .filter(|target| target.is_finite())
            .ok_or(Refusal::Unavailable)?;
        if target > 0.0 {
            return Err(Refusal::Heating);
        }
    }
    Ok(())
}

fn check_motion(status: &Value) -> Result<(), Refusal> {
    // Klipper's idle_timeout enters Printing on toolhead activity, including
    // manual moves. Ready follows a drained motion queue; Idle follows the
    // timeout (or initial startup). Neither replaces the job or heater checks.
    // https://www.klipper3d.org/Status_Reference.html#idle_timeout
    match status
        .pointer("/idle_timeout/state")
        .and_then(Value::as_str)
    {
        Some("Idle" | "Ready") => Ok(()),
        Some("Printing") => Err(Refusal::Busy),
        _ => Err(Refusal::Unavailable),
    }
}
