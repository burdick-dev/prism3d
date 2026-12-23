//! The card's detail from Klipper: the part fan and generic fans, and the layer from
//! `print_stats.info`.

use serde_json::Value;

use super::control::settable_name;
use crate::printers::motion::STEPS;
use crate::printers::status::Details;
use crate::printers::status::Fan;
use crate::printers::status::Motion;

pub(super) const GENERIC_FAN: &str = "fan_generic ";

/// The part fan as "Part", then each generic fan by its configured name, at 0 to 100 percent.
/// Each is set by its Klipper object name, unless that name could carry more G-code; see
/// `control::set_fan`.
fn fans(status: &Value) -> Vec<Fan> {
    let speed = |value: &Value| value.get("speed").and_then(Value::as_f64);
    let part = status.get("fan").and_then(speed).map(|speed| Fan {
        label: "Part".to_string(),
        percent: (speed * 100.0).round(),
        id: Some("fan".to_string()),
    });
    let mut generic: Vec<Fan> = status
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(name, value)| {
            let label = name.strip_prefix(GENERIC_FAN)?;
            Some(Fan {
                label: fan_label(label),
                percent: (speed(value)? * 100.0).round(),
                id: settable_name(name).map(|_| name.clone()),
            })
        })
        .collect();
    generic.sort_by(|a, b| a.label.cmp(&b.label));
    part.into_iter().chain(generic).collect()
}

/// `exhaust_fan` reads as "Exhaust": underscores become spaces, and a trailing "fan" goes.
fn fan_label(name: &str) -> String {
    let words = name.replace('_', " ");
    let words = words.trim().trim_end_matches(" fan").trim();
    let mut chars = words.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

/// Klipper's homed axes, position, and limits from `toolhead`, and whether the active extruder
/// is hot enough to extrude (`can_extrude`, against its configured `min_extrude_temp`).
pub(super) fn motion(status: &Value) -> Option<Motion> {
    let toolhead = status.get("toolhead")?;
    let triple = |key: &str| -> Option<[f64; 3]> {
        let values = toolhead.get(key)?.as_array()?;
        let at = |index: usize| values.get(index)?.as_f64();
        Some([at(0)?, at(1)?, at(2)?])
    };
    let extruder = toolhead
        .get("extruder")
        .and_then(Value::as_str)
        .unwrap_or("extruder");
    Some(Motion {
        homed: toolhead
            .get("homed_axes")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        position: triple("position"),
        minimum: triple("axis_minimum"),
        maximum: triple("axis_maximum"),
        can_extrude: status
            .pointer(&format!("/{extruder}/can_extrude"))
            .and_then(Value::as_bool)
            .unwrap_or(false),
        extrude_from: None,
        steps: STEPS.to_vec(),
    })
}

/// Layer numbers from the same `print_stats` snapshot as the job state and filename.
pub(super) fn read_layers(info: &Value, details: &mut Details) {
    let layer = |key: &str| {
        info.get(key)
            .and_then(Value::as_u64)
            .and_then(|value| u32::try_from(value).ok())
    };
    details.layer = layer("current_layer");
    details.total_layers = layer("total_layer").filter(|total| *total > 0);
}

pub(super) fn details(status: &Value) -> Details {
    Details {
        fans: fans(status),
        motion: motion(status),
        ..Details::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::printers::moonraker::readings::parse_readings;
    use crate::printers::moonraker::readings::wanted_objects;

    #[test]
    fn part_and_generic_fans_are_read_when_the_printer_has_them() {
        let objects = [
            "fan",
            "fan_generic exhaust_fan",
            "fan_generic cavity",
            "heater_fan hotend",
        ];
        let wanted = wanted_objects(&objects);
        assert_eq!(
            wanted,
            ["fan", "fan_generic exhaust_fan", "fan_generic cavity"]
        );
        let status = serde_json::json!({
            "fan": {"speed": 0.5},
            "fan_generic exhaust_fan": {"speed": 1.0},
            "fan_generic cavity": {"speed": 0.0}
        });
        let details = parse_readings(&status, false).details;
        let fans: Vec<_> = details
            .fans
            .iter()
            .map(|fan| (fan.label.as_str(), fan.percent))
            .collect();
        assert_eq!(fans, [("Part", 50.0), ("Cavity", 0.0), ("Exhaust", 100.0)]);
    }

    #[test]
    fn absent_or_invalid_layer_numbers_remain_unknown() {
        let mut details = Details::default();
        let sliced = serde_json::json!({"current_layer": 12, "total_layer": 240});
        read_layers(&sliced, &mut details);
        assert_eq!((details.layer, details.total_layers), (Some(12), Some(240)));
        for unknown in [
            Value::Null,
            serde_json::json!({"current_layer": null, "total_layer": 0}),
            serde_json::json!({"current_layer": "12", "total_layer": 4_294_967_296_u64}),
        ] {
            read_layers(&unknown, &mut details);
            assert_eq!(details, Details::default());
        }
    }

    #[test]
    fn a_fan_whose_name_could_carry_more_gcode_is_shown_but_not_offered_for_setting() {
        let status = serde_json::json!({
            "fan_generic exhaust.fan": {"speed": 0.5},
            "fan_generic odd;name": {"speed": 0.0}
        });
        let ids: Vec<_> = fans(&status)
            .into_iter()
            .map(|fan| (fan.label, fan.id))
            .collect();
        assert_eq!(
            ids,
            [
                (
                    "Exhaust.fan".to_string(),
                    Some("fan_generic exhaust.fan".to_string())
                ),
                ("Odd;name".to_string(), None)
            ]
        );
    }

    #[test]
    fn the_toolhead_gives_homed_axes_position_limits_and_whether_it_can_extrude() {
        let status = serde_json::json!({
            "toolhead": {
                "homed_axes": "xy", "extruder": "extruder1",
                "position": [10.0, 20.0, 30.0, 4.0],
                "axis_minimum": [0.0, 0.0, -2.0, 0.0],
                "axis_maximum": [270.0, 270.0, 250.0, 0.0]
            },
            "extruder": {"can_extrude": false},
            "extruder1": {"can_extrude": true}
        });
        assert_eq!(
            motion(&status),
            Some(Motion {
                homed: "xy".to_string(),
                position: Some([10.0, 20.0, 30.0]),
                minimum: Some([0.0, 0.0, -2.0]),
                maximum: Some([270.0, 270.0, 250.0]),
                can_extrude: true,
                steps: vec![1.0, 10.0, 50.0],
                ..Motion::default()
            })
        );
        assert_eq!(motion(&serde_json::json!({"fan": {"speed": 0.0}})), None);
    }
}
