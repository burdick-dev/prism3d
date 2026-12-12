//! Reads the heaters, the active toolhead, the chamber, and the loaded slots.

use serde_json::Value;

use super::details;
use super::request;
use crate::printers::status::Position;
use crate::printers::status::Readings;
use crate::printers::status::Slot;
use crate::printers::status::Toolhead;

/// `None` when a query failed. A missing object in a successful body is a real reading.
///
/// The objects are discovered on each poll, so a printer with four toolheads
/// reports four, and a chamber sensor appears only when the printer has one.
pub(super) async fn readings(
    http: &reqwest::Client,
    address: &str,
    token: Option<&str>,
) -> Option<Readings> {
    let status = query_status(http, address, token, false).await?;
    Some(parse_readings(&status))
}

pub(super) async fn query_status(
    http: &reqwest::Client,
    address: &str,
    token: Option<&str>,
    require_all_toolheads: bool,
) -> Option<Value> {
    let listed = request(http, &format!("{address}/printer/objects/list"), token)
        .send()
        .await
        .ok()?;
    if !listed.status().is_success() {
        return None;
    }
    let listed: Value = listed.json().await.ok()?;
    let objects: Vec<&str> = listed
        .pointer("/result/objects")?
        .as_array()?
        .iter()
        .filter_map(Value::as_str)
        .collect();
    let wanted = wanted_objects(&objects);
    let query = wanted
        .iter()
        .map(|name| urlencoding::encode(name).into_owned())
        .collect::<Vec<_>>()
        .join("&");
    let response = request(
        http,
        &format!("{address}/printer/objects/query?{query}"),
        token,
    )
    .send()
    .await
    .ok()?;
    if !response.status().is_success() {
        return None;
    }
    let mut body: Value = response.json().await.ok()?;
    let status = body.pointer_mut("/result/status")?.take();
    // Missing objects can be omitted in the dashboard, but a power-off check
    // needs every listed extruder so an unreported hotend cannot be missed.
    if require_all_toolheads
        && wanted
            .iter()
            .filter(|name| extruder_index(name).is_some())
            .any(|name| status.get(name).is_none())
    {
        return None;
    }
    Some(status)
}

const CHAMBER_SENSORS: [&str; 2] = ["temperature_sensor chamber", "temperature_sensor cavity"];

fn extruder_index(name: &str) -> Option<u32> {
    let suffix = name.strip_prefix("extruder")?;
    if suffix.is_empty() {
        Some(0)
    } else {
        suffix.parse().ok()
    }
}

const LIGHT_KINDS: [&str; 3] = ["led ", "neopixel ", "dotstar "];

/// The light a control switches: one whose name says it lights the chamber, else the first.
pub(super) fn light_object<'a>(objects: &[&'a str]) -> Option<&'a str> {
    let lights: Vec<&str> = objects
        .iter()
        .copied()
        .filter(|name| LIGHT_KINDS.iter().any(|kind| name.starts_with(kind)))
        .collect();
    lights
        .iter()
        .copied()
        .find(|name| {
            ["cavity", "chamber", "light"]
                .iter()
                .any(|hint| name.contains(hint))
        })
        .or(lights.first().copied())
}

/// On when any color channel of the light is above zero.
fn light_on(status: &Value) -> Option<bool> {
    let (_, light) = status
        .as_object()?
        .iter()
        .find(|(name, _)| LIGHT_KINDS.iter().any(|kind| name.starts_with(kind)))?;
    let channels = light.get("color_data")?.as_array()?;
    Some(
        channels
            .iter()
            .filter_map(Value::as_array)
            .flatten()
            .filter_map(Value::as_f64)
            .any(|level| level > 0.0),
    )
}

pub(super) fn wanted_objects<'a>(objects: &[&'a str]) -> Vec<&'a str> {
    let mut extruders: Vec<(u32, &str)> = objects
        .iter()
        .filter_map(|name| extruder_index(name).map(|index| (index, *name)))
        .collect();
    extruders.sort();
    let mut wanted: Vec<&str> = extruders.into_iter().map(|(_, name)| name).collect();
    for name in [
        "heater_bed",
        "toolhead",
        "print_task_config",
        "print_stats",
        "virtual_sdcard",
        "fan",
    ] {
        if objects.contains(&name) {
            wanted.push(name);
        }
    }
    if let Some(chamber) = CHAMBER_SENSORS
        .iter()
        .find(|sensor| objects.contains(sensor))
    {
        wanted.push(chamber);
    }
    wanted.extend(light_object(objects));
    wanted.extend(
        objects
            .iter()
            .copied()
            .filter(|name| name.starts_with(details::GENERIC_FAN)),
    );
    wanted
}

fn temperature(status: &Value, object: &str) -> Option<f64> {
    status.get(object)?.get("temperature")?.as_f64()
}

pub(super) fn parse_readings(status: &Value) -> Readings {
    let active = status.pointer("/toolhead/extruder").and_then(Value::as_str);
    let mut extruders: Vec<(u32, &str, &Value)> = status
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(name, value)| extruder_index(name).map(|index| (index, name.as_str(), value)))
        .collect();
    extruders.sort_by_key(|(index, _, _)| *index);
    let toolheads: Vec<Toolhead> = extruders
        .iter()
        .map(|(index, name, value)| Toolhead {
            label: format!("T{}", index + 1),
            temperature: value.get("temperature").and_then(Value::as_f64),
            target: value.get("target").and_then(Value::as_f64),
            active: extruders.len() > 1 && active == Some(*name),
            nozzle: None,
        })
        .collect();
    let nozzle = toolheads
        .iter()
        .find(|toolhead| toolhead.active)
        .or(toolheads.first())
        .and_then(|toolhead| toolhead.temperature);
    let slots = status.get("print_task_config").map(parse_slots);
    let mut readings = Readings {
        nozzle,
        bed: temperature(status, "heater_bed"),
        chamber: CHAMBER_SENSORS
            .iter()
            .find_map(|sensor| temperature(status, sensor)),
        bed_target: status.pointer("/heater_bed/target").and_then(Value::as_f64),
        chamber_target: None,
        toolheads,
        positions: slots.as_ref().map(|slots| positions(slots)),
        slots,
        light: light_on(status),
        details: details::details(status),
    };
    readings.feed_toolheads_from_slots();
    readings
}

/// Snapmaker reports one entry per feed channel in `print_task_config`.
fn parse_slots(config: &Value) -> Vec<Slot> {
    let list = |key: &str| {
        config
            .get(key)
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    };
    let exist = list("filament_exist");
    let kinds = list("filament_type");
    let colors = list("filament_color_rgba");
    exist
        .iter()
        .enumerate()
        .map(|(index, loaded)| {
            let loaded = loaded.as_bool().unwrap_or(false);
            let material = kinds
                .get(index)
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|kind| loaded && !kind.is_empty() && !kind.eq_ignore_ascii_case("none"))
                .map(str::to_string);
            let color = colors
                .get(index)
                .and_then(Value::as_str)
                .filter(|rgba| {
                    loaded && rgba.len() >= 6 && rgba[..6].chars().all(|c| c.is_ascii_hexdigit())
                })
                .map(|rgba| format!("#{}", &rgba[..6]));
            Slot {
                index: index + 1,
                loaded,
                material,
                color,
                holder: Some(format!("external:{}", index + 1)),
                ..Slot::default()
            }
        })
        .collect()
}

/// Each feed channel is an external holder of its own, "External 1" to "External 4" on a U1.
fn positions(slots: &[Slot]) -> Vec<Position> {
    slots
        .iter()
        .map(|slot| Position {
            holder: format!("external:{}", slot.index),
            label: Some(format!("External {}", slot.index)),
            position: 1,
            slot: slot.clone(),
            ..Position::default()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_chamber_light_is_preferred_and_read_as_on_when_any_channel_is_lit() {
        let objects = ["led status_led", "led cavity_led", "output_pin e0_heat_sw"];
        assert_eq!(light_object(&objects), Some("led cavity_led"));
        assert_eq!(light_object(&["neopixel strip"]), Some("neopixel strip"));
        assert_eq!(light_object(&["output_pin e0_heat_sw"]), None);
        let off = serde_json::json!({"led cavity_led": {"color_data": [[0.0, 0.0, 0.0, 0.0]]}});
        let on = serde_json::json!({"led cavity_led": {"color_data": [[0.0, 0.0, 0.0, 0.6]]}});
        assert_eq!(parse_readings(&off).light, Some(false));
        assert_eq!(parse_readings(&on).light, Some(true));
        assert_eq!(parse_readings(&serde_json::json!({})).light, None);
    }

    #[test]
    fn a_toolchanger_reports_every_toolhead_and_marks_the_active_one() {
        let objects = [
            "extruder_offset_calibration",
            "extruder3",
            "extruder",
            "extruder1",
            "extruder2",
            "heater_bed",
            "toolhead",
            "temperature_sensor cavity",
            "print_task_config",
            "tmc2209 extruder",
        ];
        assert_eq!(
            wanted_objects(&objects),
            [
                "extruder",
                "extruder1",
                "extruder2",
                "extruder3",
                "heater_bed",
                "toolhead",
                "print_task_config",
                "temperature_sensor cavity"
            ]
        );
        let status = serde_json::json!({
            "extruder": {"temperature": 22.0, "target": 0.0},
            "extruder1": {"temperature": 23.0, "target": 0.0},
            "extruder2": {"temperature": 210.0, "target": 210.0},
            "extruder3": {"temperature": 21.0, "target": 0.0},
            "toolhead": {"extruder": "extruder2"},
            "heater_bed": {"temperature": 60.0},
            "temperature_sensor cavity": {"temperature": 35.0},
            "print_task_config": {
                "filament_exist": [true, false, true, true],
                "filament_type": ["PLA", "NONE", "NONE", "PETG"],
                "filament_color_rgba": ["FF8800FF", "FFFFFFFF", "00FF00FF", "zzzzzzzz"]
            }
        });
        let readings = parse_readings(&status);
        let labels: Vec<_> = readings
            .toolheads
            .iter()
            .map(|t| t.label.as_str())
            .collect();
        assert_eq!(labels, ["T1", "T2", "T3", "T4"]);
        assert!(readings.toolheads[2].active);
        assert_eq!(readings.toolheads.iter().filter(|t| t.active).count(), 1);
        assert_eq!(readings.nozzle, Some(210.0));
        assert_eq!(readings.bed, Some(60.0));
        assert_eq!(readings.chamber, Some(35.0));
        let slots = readings.slots.unwrap();
        assert_eq!(slots[0].material.as_deref(), Some("PLA"));
        assert_eq!(slots[0].color.as_deref(), Some("#FF8800"));
        assert!(!slots[1].loaded);
        assert_eq!(slots[1].color, None);
        assert!(slots[2].loaded);
        assert_eq!(slots[2].material, None);
        assert_eq!(slots[3].color, None);
        let first = readings.toolheads[0].nozzle.as_ref().unwrap();
        assert_eq!(
            (first.filament.as_deref(), first.filament_color.as_deref()),
            (Some("PLA"), Some("#FF8800"))
        );
        assert_eq!(readings.toolheads[1].nozzle, None);
    }

    #[test]
    fn each_feed_channel_is_an_external_holder_empty_or_not() {
        let status = serde_json::json!({
            "extruder": {"temperature": 22.0},
            "print_task_config": {
                "filament_exist": [true, false, true, true],
                "filament_type": ["PLA", "NONE", "NONE", "PETG"],
                "filament_color_rgba": ["FF8800FF", "FFFFFFFF", "00FF00FF", "zzzzzzzz"]
            }
        });
        let readings = parse_readings(&status);
        let holders: Vec<_> = readings
            .positions
            .as_ref()
            .unwrap()
            .iter()
            .map(|position| {
                (
                    position.holder.as_str(),
                    position.label.as_deref(),
                    position.slot.loaded,
                )
            })
            .collect();
        assert_eq!(
            holders,
            [
                ("external:1", Some("External 1"), true),
                ("external:2", Some("External 2"), false),
                ("external:3", Some("External 3"), true),
                ("external:4", Some("External 4"), true),
            ],
            "each channel is an external holder"
        );
    }

    #[test]
    fn a_single_nozzle_is_not_marked_active_and_reports_no_slots() {
        let status = serde_json::json!({
            "extruder": {"temperature": 200.0},
            "toolhead": {"extruder": "extruder"},
            "heater_bed": {"temperature": 55.0}
        });
        let readings = parse_readings(&status);
        assert_eq!(readings.toolheads.len(), 1);
        assert!(!readings.toolheads[0].active);
        assert_eq!(readings.nozzle, Some(200.0));
        assert_eq!(readings.chamber, None);
        assert_eq!(readings.slots, None);
        assert_eq!(readings.positions, None);
    }
}
