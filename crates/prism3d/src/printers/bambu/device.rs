//! The parts of a Bambu report beyond the job, the heaters, and the filament: the nozzle rack,
//! fans, door, Wi-Fi, notices, and layers.

use serde_json::Value;

use crate::printers::status::Details;
use crate::printers::status::Fan;
use crate::printers::status::Nozzle;

/// A number sent as a JSON number or as a decimal string.
pub(super) fn number(value: &Value) -> Option<f64> {
    value
        .as_f64()
        .or_else(|| value.as_str()?.trim().parse().ok())
}

/// A bit field sent as a JSON number or as a hexadecimal string.
pub(super) fn bits(value: &Value) -> Option<u64> {
    if let Some(number) = value.as_u64() {
        return Some(number);
    }
    if let Some(signed) = value.as_i64() {
        return u32::try_from(signed & 0xFFFF_FFFF).ok().map(u64::from);
    }
    u64::from_str_radix(value.as_str()?.trim().trim_start_matches("0x"), 16).ok()
}

/// The card's detail: layers, plate, fans, the nozzle rack, door, Wi-Fi, and notices.
pub(super) fn details(print: &Value) -> Details {
    let count = |key: &str| {
        print
            .get(key)
            .and_then(number)
            .filter(|value| *value >= 0.0)
            .map(|value| value as u32)
    };
    Details {
        layer: count("layer_num"),
        total_layers: count("total_layer_num").filter(|total| *total > 0),
        plate: print
            .get("gcode_file")
            .and_then(Value::as_str)
            .and_then(plate),
        fans: fans(print),
        nozzles: nozzles(print.get("device").unwrap_or(&Value::Null)),
        units: Vec::new(),
        door_open: door(print),
        wifi_dbm: print.get("wifi_signal").and_then(wifi),
        notices: print
            .get("hms")
            .and_then(Value::as_array)
            .map(|list| notices(list)),
    }
}

/// The plate number in a path such as `/data/Metadata/plate_10.gcode`.
fn plate(file: &str) -> Option<u32> {
    let after = &file[file.rfind("plate_")? + "plate_".len()..];
    after.strip_suffix(".gcode")?.parse().ok()
}

const FAN_NAMES: [(u64, &str); 4] = [
    (1, "Part"),
    (2, "Auxiliary"),
    (3, "Chamber"),
    (10, "Auxiliary 2"),
];

/// Newer printers report fans in `device.airduct.parts`: the fan in bits 4 to 11 of `id`, and
/// its percentage in the low byte of `state`. Older ones send 0 to 15 steps per fan.
fn fans(print: &Value) -> Vec<Fan> {
    let parts: Vec<(u64, f64)> = print
        .pointer("/device/airduct/parts")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|part| {
            let id = (part.get("id").and_then(bits)? >> 4) & 0xFF;
            let percent = part.get("state").and_then(bits)? & 0xFF;
            Some((id, percent as f64))
        })
        .collect();
    let complete = [1, 2]
        .iter()
        .all(|id| parts.iter().any(|(part, _)| part == id));
    if complete {
        return FAN_NAMES
            .iter()
            .filter_map(|(id, label)| {
                let (_, percent) = parts.iter().find(|(part, _)| part == id)?;
                Some(Fan {
                    label: (*label).to_string(),
                    percent: *percent,
                })
            })
            .collect();
    }
    [
        ("cooling_fan_speed", "Part"),
        ("big_fan1_speed", "Auxiliary"),
        ("big_fan2_speed", "Chamber"),
    ]
    .iter()
    .filter_map(|(key, label)| {
        let steps = print.get(*key).and_then(number)?;
        (0.0..=15.0).contains(&steps).then(|| Fan {
            label: (*label).to_string(),
            percent: (steps / 15.0 * 100.0).round(),
        })
    })
    .collect()
}

/// The H2 nozzle rack in `device.nozzle.info`: ids 16 and up are rack positions, 0 and 1 the
/// right and left hotends. `tar_id` is the nozzle being fitted, or the one in use.
fn nozzles(device: &Value) -> Vec<Nozzle> {
    let Some(list) = device.pointer("/nozzle/info").and_then(Value::as_array) else {
        return Vec::new();
    };
    if list.len() < 2 {
        return Vec::new();
    }
    let current = device.pointer("/nozzle/tar_id").and_then(bits);
    let mut nozzles: Vec<(u64, Nozzle)> = list
        .iter()
        .filter_map(|entry| {
            let id = entry.get("id").and_then(bits)?;
            let label = match id {
                16.. => (id - 15).to_string(),
                0 => "Right".to_string(),
                _ => "Left".to_string(),
            };
            let color = ["color_m", "filament_colour"]
                .iter()
                .find_map(|key| entry.get(*key).and_then(Value::as_str))
                .and_then(hex_color);
            Some((
                id,
                Nozzle {
                    label,
                    diameter: entry.get("diameter").and_then(number),
                    color,
                    active: current == Some(id),
                },
            ))
        })
        .collect();
    // The rack in order, then the left and right hotends.
    nozzles.sort_by_key(|(id, _)| match *id {
        16.. => *id,
        hotend => u64::MAX - hotend,
    });
    nozzles.into_iter().map(|(_, nozzle)| nozzle).collect()
}

/// `RRGGBB` or `RRGGBBAA` as `#RRGGBB`; nothing for an empty or transparent colour.
pub(super) fn hex_color(rgba: &str) -> Option<String> {
    let rgba = rgba.trim().trim_start_matches('#');
    let valid = rgba.len() >= 6
        && rgba.is_char_boundary(6)
        && rgba[..6].chars().all(|c| c.is_ascii_hexdigit());
    let transparent = rgba.len() == 8 && rgba.ends_with("00");
    (valid && !transparent).then(|| format!("#{}", rgba[..6].to_ascii_uppercase()))
}

const DOOR_OPEN: u64 = 0x0080_0000;

/// Bit 23 of `stat`, or of `home_flag` on printers that send no `stat`. Only models with a door
/// sensor show it; the model list decides that.
fn door(print: &Value) -> Option<bool> {
    let flags = print
        .get("stat")
        .or_else(|| print.get("home_flag"))
        .and_then(bits)?;
    Some(flags & DOOR_OPEN != 0)
}

/// `-56dBm` as -56. A printer on Ethernet, or with Wi-Fi off, reports -90.
fn wifi(value: &Value) -> Option<i32> {
    let dbm = match value {
        Value::String(text) => text.trim().trim_end_matches("dBm").trim().parse().ok()?,
        other => i32::try_from(other.as_i64()?).ok()?,
    };
    (dbm != -90 && dbm < 0).then_some(dbm)
}

/// Entries in `hms` whose level, the top 16 bits of `code`, is an error, warning, or notice.
fn notices(list: &[Value]) -> u32 {
    let raised = list
        .iter()
        .filter_map(|entry| entry.get("code").and_then(bits))
        .filter(|code| (1..=3).contains(&(code >> 16)))
        .count();
    u32::try_from(raised).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_nozzle_rack_lists_each_nozzle_with_its_size_colour_and_the_one_in_use() {
        let device = json!({"nozzle": {"tar_id": 17, "info": [
            {"id": 17, "diameter": "0.4", "color_m": "F2F2F2FF"},
            {"id": 16, "diameter": 0.4, "color_m": "1F4FBFFF"},
            {"id": 18, "diameter": 0.6, "color_m": "00000000"}
        ]}});
        let rack: Vec<_> = nozzles(&device)
            .into_iter()
            .map(|n| (n.label, n.diameter, n.color, n.active))
            .collect();
        assert_eq!(
            rack,
            [
                (
                    "1".to_string(),
                    Some(0.4),
                    Some("#1F4FBF".to_string()),
                    false
                ),
                (
                    "2".to_string(),
                    Some(0.4),
                    Some("#F2F2F2".to_string()),
                    true
                ),
                ("3".to_string(), Some(0.6), None, false),
            ]
        );
        assert!(nozzles(&json!({"nozzle": {"info": [{"id": 0, "diameter": 0.4}]}})).is_empty());
    }

    #[test]
    fn fans_come_from_the_air_duct_when_it_is_complete_and_from_steps_otherwise() {
        let duct = json!({"device": {"airduct": {"parts": [
            {"id": 0x10, "state": 0x1_0032},
            {"id": 0x20, "state": 100},
            {"id": 0x30, "state": 0}
        ]}}, "cooling_fan_speed": "15"});
        let duct_fans: Vec<_> = fans(&duct)
            .into_iter()
            .map(|f| (f.label, f.percent))
            .collect();
        assert_eq!(
            duct_fans,
            [
                ("Part".into(), 50.0),
                ("Auxiliary".into(), 100.0),
                ("Chamber".into(), 0.0)
            ]
        );
        let steps = json!({"cooling_fan_speed": "15", "big_fan1_speed": "6", "big_fan2_speed": 0, "device": {"airduct": {"parts": [{"id": 0x10, "state": 5}]}}});
        let step_fans: Vec<_> = fans(&steps)
            .into_iter()
            .map(|f| (f.label, f.percent))
            .collect();
        assert_eq!(
            step_fans,
            [
                ("Part".into(), 100.0),
                ("Auxiliary".into(), 40.0),
                ("Chamber".into(), 0.0)
            ]
        );
    }

    #[test]
    fn door_wifi_notices_layers_and_plate_are_read() {
        let print = json!({
            "stat": "46A58008", "home_flag": 0,
            "wifi_signal": "-56dBm",
            "hms": [{"attr": 0x0300_0100, "code": 0x0002_0001}, {"attr": 1, "code": "00000001"}],
            "layer_num": 212, "total_layer_num": 212,
            "gcode_file": "/data/Metadata/plate_10.gcode"
        });
        let read = details(&print);
        assert_eq!(read.door_open, Some(true));
        assert_eq!(read.wifi_dbm, Some(-56));
        assert_eq!(read.notices, Some(1));
        assert_eq!(
            (read.layer, read.total_layers, read.plate),
            (Some(212), Some(212), Some(10))
        );
        let quiet = details(
            &json!({"home_flag": -8_388_609_i64, "wifi_signal": "-90dBm", "hms": [], "total_layer_num": 0}),
        );
        assert_eq!(quiet.door_open, Some(false));
        assert_eq!(quiet.wifi_dbm, None);
        assert_eq!(quiet.notices, Some(0));
        assert_eq!(quiet.total_layers, None);
        assert_eq!(plate("Benchy.gcode.3mf"), None);
    }

    #[test]
    fn an_h2c_lists_its_rack_then_its_left_and_right_hotends() {
        let device = json!({"nozzle": {"tar_id": 1, "info": [
            {"id": 0, "diameter": 0.4}, {"id": 17, "diameter": 0.4}, {"id": 1, "diameter": 0.6}, {"id": 16, "diameter": 0.2}
        ]}});
        let order: Vec<_> = nozzles(&device)
            .into_iter()
            .map(|n| (n.label, n.active))
            .collect();
        assert_eq!(
            order,
            [
                ("1".to_string(), false),
                ("2".to_string(), false),
                ("Left".to_string(), true),
                ("Right".to_string(), false)
            ]
        );
    }

    #[test]
    fn a_wifi_signal_sent_as_a_number_is_read_too() {
        assert_eq!(wifi(&json!(-61)), Some(-61));
        assert_eq!(wifi(&json!(-90)), None);
        assert_eq!(wifi(&json!("strong")), None);
    }
}
