//! The parts of a Bambu report beyond the job, the heaters, and the filament: the nozzle rack,
//! fans and air duct (see `fans`), door, Wi-Fi, notices, and layers.

use serde_json::Value;

use super::errors;
use super::fans;
use super::nozzle;
use super::stage;

use crate::printers::status::Details;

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
        fans: fans::fans(print),
        air_duct: fans::air_duct(print),
        motion: None,
        preparing: stage::preparing(print).map(str::to_string),
        nozzles: nozzle::rack(print.get("device").unwrap_or(&Value::Null)),
        units: Vec::new(),
        door_open: door(print),
        wifi_dbm: print.get("wifi_signal").and_then(wifi),
        notices: print
            .get("hms")
            .and_then(Value::as_array)
            .map(|list| notices(list)),
        errors: errors::errors(print),
    }
}

/// The plate number in a path such as `/data/Metadata/plate_10.gcode`.
pub(super) fn plate(file: &str) -> Option<u32> {
    let after = &file[file.rfind("plate_")? + "plate_".len()..];
    after.strip_suffix(".gcode")?.parse().ok()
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
    fn a_wifi_signal_sent_as_a_number_is_read_too() {
        assert_eq!(wifi(&json!(-61)), Some(-61));
        assert_eq!(wifi(&json!(-90)), None);
        assert_eq!(wifi(&json!("strong")), None);
    }
}
