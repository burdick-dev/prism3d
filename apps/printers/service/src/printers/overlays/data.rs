//! Project explicitly shared facts. Never serialize an entire printer, even
//! its guest view: a link is narrower than workshop monitoring.

use serde_json::{Value, json};

use super::super::{Printer, models};
use crate::numbers;

pub(super) fn shared(printer: &Printer, fields: &[String]) -> Value {
    let mut data = json!({});
    let status = status(printer);
    for field in fields {
        let value = match field.as_str() {
            "name" => json!(printer.name),
            "model" => json!(models::resolve(printer.model.as_deref()).name),
            "status" => json!(status),
            _ if status == "Offline" => continue,
            "nozzle" => json!(nozzle(printer)),
            "bed" => json!(printer.bed_temp),
            "chamber" => json!(printer.chamber_temp),
            _ if status == "Idle" => continue,
            "file" => json!(
                printer
                    .job_name
                    .as_deref()
                    .and_then(|path| path.rsplit(['/', '\\']).next())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
            ),
            "layers" => {
                layers(printer, &mut data);
                continue;
            }
            "progress" if status != "Preparing" => json!(
                printer
                    .job_progress
                    .and_then(|p| numbers::truncated::<u32>((p.clamp(0., 1.) * 100.).round()))
            ),
            "left" if matches!(status, "Printing" | "Paused") => json!(remaining(printer)),
            _ => continue,
        };
        if !value.is_null() {
            data[field.as_str()] = value;
        }
    }
    data
}

fn layers(printer: &Printer, data: &mut Value) {
    if let Some(details) = &printer.details
        && let Some(layer) = details.layer
    {
        data["layer"] = json!(layer);
        if let Some(total) = details.total_layers {
            data["total_layers"] = json!(total);
        }
    }
}

fn status(printer: &Printer) -> &'static str {
    if printer.status.as_deref() == Some("unavailable") {
        return "Offline";
    }
    match printer.job_state.as_deref() {
        Some("printing")
            if printer
                .details
                .as_ref()
                .is_some_and(|d| d.preparing.is_some()) =>
        {
            "Preparing"
        }
        Some("printing") => "Printing",
        Some("paused") => "Paused",
        _ if printer.plate_cleared => "Idle",
        Some("complete") => "Finished",
        Some("cancelled") => "Stopped",
        Some("error") => "Failed",
        _ => "Idle",
    }
}

fn nozzle(printer: &Printer) -> Option<f64> {
    let heads = printer
        .toolheads
        .as_deref()
        .map(Vec::as_slice)
        .unwrap_or_default();
    heads
        .iter()
        .find(|head| head.active || heads.len() == 1)
        .and_then(|head| head.temperature)
        .or(printer.nozzle_temp)
}

fn remaining(printer: &Printer) -> Option<u64> {
    let seconds = printer.remaining_seconds.or_else(|| {
        let progress = printer.job_progress?;
        let elapsed = printer.print_duration?;
        if (0.01..1.0).contains(&progress) && elapsed > 0. {
            Some(elapsed * (1. - progress) / progress)
        } else {
            None
        }
    })?;
    // A time left below zero reads as none left.
    numbers::truncated(seconds.round().max(0.))
}
