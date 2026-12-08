//! The card's detail from Klipper: the part fan and generic fans, and the layer from
//! `print_stats.info`.

use serde_json::Value;

use super::control::settable_name;
use crate::printers::status::Details;
use crate::printers::status::Fan;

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

/// The layer and layer count, when the slicer wrote them into the file.
pub(super) fn details(status: &Value) -> Details {
    let info = |key: &str| {
        status
            .pointer(&format!("/print_stats/info/{key}"))
            .and_then(Value::as_u64)
            .and_then(|value| u32::try_from(value).ok())
    };
    Details {
        layer: info("current_layer"),
        total_layers: info("total_layer").filter(|total| *total > 0),
        fans: fans(status),
        ..Details::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::printers::moonraker::readings::parse_readings;
    use crate::printers::moonraker::readings::wanted_objects;

    #[test]
    fn fans_and_layers_are_read_when_the_printer_has_them() {
        let objects = [
            "fan",
            "fan_generic exhaust_fan",
            "fan_generic cavity",
            "heater_fan hotend",
        ];
        let wanted = wanted_objects(&objects);
        assert!(wanted.contains(&"fan") && wanted.contains(&"fan_generic exhaust_fan"));
        assert!(!wanted.contains(&"heater_fan hotend"));
        let status = serde_json::json!({
            "fan": {"speed": 0.5},
            "fan_generic exhaust_fan": {"speed": 1.0},
            "fan_generic cavity": {"speed": 0.0},
            "print_stats": {"info": {"current_layer": 12, "total_layer": 240}}
        });
        let details = parse_readings(&status).details;
        let fans: Vec<_> = details
            .fans
            .iter()
            .map(|fan| (fan.label.as_str(), fan.percent))
            .collect();
        assert_eq!(fans, [("Part", 50.0), ("Cavity", 0.0), ("Exhaust", 100.0)]);
        assert_eq!((details.layer, details.total_layers), (Some(12), Some(240)));
        let unsliced =
            serde_json::json!({"print_stats": {"info": {"current_layer": null, "total_layer": 0}}});
        assert_eq!(parse_readings(&unsliced).details, Details::default());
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
}
