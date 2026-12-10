//! Bambu's error codes as Prism3D's messages (#89). Prism3D owns this table: nothing in it comes
//! from Bambu's message catalogue except the codes. A code it does not list gets its module's
//! general message, or the printer message.
//!
//! An HMS entry is a 32-bit `attr` and a 32-bit `code`, written together as 16 hex digits. The
//! attr's top byte names the module, the next the unit (such as which AMS), and the next the part
//! (for an AMS, the slot is its low digit). The code's low 16 bits name the error. `print_error` is
//! 32 bits: the module and unit, then the error.

use serde_json::Value;

use super::device::bits;
use super::device::number;
use crate::printers::errors::Raised;
use crate::printers::errors::SlotPlace;

/// The modules Prism3D tells apart: an AMS of any kind, and the rest by their number.
const AMS: [u64; 3] = [0x07, 0x12, 0x18];

/// The errors the printer raises: its HMS list and, unless a person cancelled the job, its
/// `print_error`.
pub(super) fn errors(print: &Value) -> Vec<Raised> {
    let mut raised: Vec<Raised> = print
        .get("hms")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|entry| hms(entry, print))
        .collect();
    if let Some(error) = print_error(print) {
        raised.push(error);
    }
    raised
}

fn hms(entry: &Value, print: &Value) -> Option<Raised> {
    let attr = entry.get("attr").and_then(bits)?;
    let code = entry.get("code").and_then(bits)?;
    let module = attr >> 24;
    let part = (attr >> 8) & 0xFF;
    let message = hms_message(module, part, code & 0xFFFF);
    let unit = AMS
        .contains(&module)
        .then(|| ams_unit(print, module, (attr >> 16) & 0xFF))
        .flatten();
    let slot = matches!(message, "filament.ran_out" | "filament.unknown_spool")
        .then_some(unit)
        .flatten()
        .map(|unit| SlotPlace {
            unit,
            index: (part & 0xF) as usize + 1,
        });
    let heater = (message == "temperature.heater_fault")
        .then(|| heater(print, part))
        .flatten();
    let digits = format!("{attr:08X}{code:08X}");
    let shown = format!(
        "{}-{}-{}-{}",
        &digits[..4],
        &digits[4..8],
        &digits[8..12],
        &digits[12..]
    );
    let link = format!("https://e.bambulab.com/index.php?e={digits}&s=device_hms&lang=en");
    Some(
        Raised::new(message)
            .with_code(format!("HMS {shown}"), Some(link))
            .in_slot(slot)
            .in_unit(unit)
            .on_heater(heater),
    )
}

/// The unit an AMS entry names, by its place in the report's AMS list. An AMS HT's unit is listed
/// from 128, so a code that counts it from 0 is moved up.
fn ams_unit(print: &Value, module: u64, unit: u64) -> Option<usize> {
    let id = if module == 0x18 && unit < 0x80 {
        0x80 + unit
    } else {
        unit
    };
    print
        .pointer("/ams/ams")?
        .as_array()?
        .iter()
        .position(|listed| listed.get("id").and_then(number) == Some(id as f64))
}

/// The heater a heater fault names, as the card's tiles name it: part 01 is the bed, 02 the only
/// nozzle or, on a printer with two, the right one, and 1E the left one.
fn heater(print: &Value, part: u64) -> Option<String> {
    let pair = print
        .pointer("/device/extruder/info")
        .and_then(Value::as_array)
        .is_some_and(|list| list.len() > 1);
    let name = match (part, pair) {
        (0x01, _) => "bed",
        (0x02, false) => "T1",
        (0x02, true) => "Right",
        (0x1E, true) => "Left",
        _ => return None,
    };
    Some(name.to_string())
}

fn hms_message(module: u64, part: u64, error: u64) -> &'static str {
    if AMS.contains(&module) {
        return ams_hms(part >> 4, error);
    }
    match (module, part, error) {
        (0x03, 0xA1, 0x0001) => "temperature.chamber_hot",
        (0x03, 0xA4, 0x0001..=0x0004) => "temperature.cooling",
        (0x03, 0x01 | 0x02 | 0x1E, 0x0001..=0x0003 | 0x0006 | 0x0007) => "temperature.heater_fault",
        (0x0C, 0x03, 0x000E | 0x001C) => "extrusion.clogged",
        (0x0C, 0x03, 0x000D) => "extrusion.poor",
        (0x0C, 0x03, 0x0008 | 0x001B) => "monitor.spaghetti",
        (0x0C, 0x03, 0x0007) => "plate.first_layer",
        (0x0C, 0x03, 0x0010) => "plate.foreign_object",
        (0x0C, 0x03, 0x000C | 0x0019) => "plate.not_detected",
        (0x0C, 0x03, 0x0012..=0x0016 | 0x0018) | (0x0C, 0x01, 0x0008) | (0x0C, 0x04, 0x0026) => {
            "monitor.unavailable"
        }
        (0x05, 0x04, 0x0044..=0x0048) | (0x05, 0x03 | 0x05, 0x000E..=0x0012) => {
            "maintenance.firmware"
        }
        (0x05, _, _) => "hardware.fault",
        _ => "printer.message",
    }
}

/// An AMS entry, by the part's high digit (the low one is the slot) and the error.
fn ams_hms(part: u64, error: u64) -> &'static str {
    match (part, error) {
        (0x2, 0x0001 | 0x0005) | (0x7, 0x0007) => "filament.ran_out",
        (0x2, 0x0002) => "filament.switched",
        (0x2, 0x0003 | 0x0004) => "filament.broken",
        (0x2, 0x0006 | 0x0009) | (0x7, 0x0001 | 0x0006) => "extrusion.clogged",
        (0x2, 0x000A | 0x0010..=0x0012 | 0x0024 | 0x0025) | (0x7, 0x0002 | 0x0004 | 0x0005) => {
            "filament.not_feeding"
        }
        (0x2, 0x0081..=0x0086) | (0x3, _) => "filament.unknown_spool",
        (0x6, 0x0001) | (0x1, 0x0002) => "filament.tangled",
        _ => "filament.unit_fault",
    }
}

/// The printer's error code for its job, while the job is paused or failed and a person did not
/// cancel it. A report keeps the last code it was sent, so in any other state the code may be an
/// earlier job's. Bambu's help pages are for HMS codes, so this one is shown without a link (#112).
fn print_error(print: &Value) -> Option<Raised> {
    let error = print.get("print_error").and_then(bits)?;
    let general = match print.get("gcode_state").and_then(Value::as_str) {
        Some("FAILED") => "printer.failed",
        Some("PAUSE") => "printer.needs_person",
        _ => return None,
    };
    if error == 0 || super::stage::cancelled(print) {
        return None;
    }
    let message = print_error_message(error >> 24, error & 0xFFFF).unwrap_or(general);
    let shown = format!("{:04X}-{:04X}", error >> 16, error & 0xFFFF);
    Some(Raised::new(message).with_code(shown, None))
}

fn print_error_message(module: u64, error: u64) -> Option<&'static str> {
    if AMS.contains(&module) {
        return match error {
            0x8011 => Some("filament.ran_out"),
            0x8010 => Some("filament.tangled"),
            0x8003 | 0x8007 | 0x8013 => Some("extrusion.clogged"),
            0x8016 => Some("extrusion.poor"),
            0x8006 | 0x800A => Some("filament.not_feeding"),
            _ => None,
        };
    }
    Some(match (module, error) {
        (0x03, 0x4006 | 0x8016 | 0x801C | 0x801E) => "extrusion.clogged",
        (0x03, 0x800D | 0x801A) => "extrusion.poor",
        (0x03, 0x8003) | (0x0C, 0x8042 | 0xC004) => "monitor.spaghetti",
        (0x03 | 0x0C, 0x8017) => "plate.foreign_object",
        (0x03, 0x8019 | 0x8049) | (0x0C, 0x8009 | 0x403D) => "plate.not_detected",
        (0x03, 0x8062..=0x8064) => "temperature.chamber_hot",
        (0x0C, 0x8016 | 0x8018) => "monitor.unavailable",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn messages(print: Value) -> Vec<(String, Option<String>)> {
        errors(&print)
            .into_iter()
            .map(|raised| (raised.message, raised.code))
            .collect()
    }

    #[test]
    fn hms_codes_map_to_messages_whichever_ams_and_slot_raised_them() {
        let print = json!({"hms": [
            {"attr": 0x0702_2100_u32, "code": 0x0002_0001},
            {"attr": "18036300", "code": "00020001"},
            {"attr": 0x0C00_0300, "code": 0x0002_001C},
        ]});
        assert_eq!(
            messages(print),
            [
                (
                    "filament.ran_out".into(),
                    Some("HMS 0702-2100-0002-0001".into())
                ),
                (
                    "filament.tangled".into(),
                    Some("HMS 1803-6300-0002-0001".into())
                ),
                (
                    "extrusion.clogged".into(),
                    Some("HMS 0C00-0300-0002-001C".into())
                ),
            ]
        );
    }

    #[test]
    fn a_runout_names_its_slot_by_the_units_place_in_the_ams_list() {
        let print = json!({
            "ams": {"ams": [{"id": "0"}, {"id": "2"}, {"id": "128"}]},
            "hms": [
                {"attr": 0x0702_2100_u32, "code": 0x0002_0001},
                {"attr": 0x1800_2300_u32, "code": 0x0002_0001},
                {"attr": 0x0703_2000_u32, "code": 0x0002_0001},
                {"attr": 0x0702_6100_u32, "code": 0x0002_0001},
            ]
        });
        let slots: Vec<Option<SlotPlace>> =
            errors(&print).iter().map(|raised| raised.slot).collect();
        assert_eq!(
            slots,
            [
                Some(SlotPlace { unit: 1, index: 2 }),
                Some(SlotPlace { unit: 2, index: 4 }),
                None,
                None,
            ]
        );
    }

    #[test]
    fn a_spool_or_unit_problem_names_its_slot_or_unit() {
        let print = json!({
            "ams": {"ams": [{"id": "0"}, {"id": "1"}]},
            "hms": [
                {"attr": 0x0701_2200_u32, "code": 0x0002_0081},
                {"attr": 0x0700_8000_u32, "code": 0x0002_0001},
            ]
        });
        let raised = errors(&print);
        assert_eq!(raised[0].message, "filament.unknown_spool");
        assert_eq!(raised[0].slot, Some(SlotPlace { unit: 1, index: 3 }));
        assert_eq!(raised[1].message, "filament.unit_fault");
        assert_eq!((raised[1].slot, raised[1].unit), (None, Some(0)));
    }

    #[test]
    fn a_heater_fault_names_the_heater_as_its_tile_does() {
        let heaters = |print: Value| -> Vec<Option<String>> {
            errors(&print)
                .into_iter()
                .map(|raised| raised.heater)
                .collect()
        };
        let hms = json!([
            {"attr": 0x0300_0100, "code": 0x0001_0001},
            {"attr": 0x0300_0200, "code": 0x0001_0001},
            {"attr": 0x0300_1E00, "code": 0x0001_0006},
        ]);
        let one = json!({"hms": hms});
        assert_eq!(heaters(one), [Some("bed".into()), Some("T1".into()), None]);
        let two = json!({"hms": hms, "device": {"extruder": {"info": [{"id": 0}, {"id": 1}]}}});
        assert_eq!(
            heaters(two),
            [
                Some("bed".into()),
                Some("Right".into()),
                Some("Left".into())
            ]
        );
    }

    #[test]
    fn an_hms_code_links_to_bambus_page_for_it_without_the_printers_serial() {
        let raised = errors(&json!({"hms": [{"attr": 0x0300_A100, "code": 0x0001_0001}]}));
        assert_eq!(raised[0].message, "temperature.chamber_hot");
        assert_eq!(
            raised[0].link.as_deref(),
            Some("https://e.bambulab.com/index.php?e=0300A10000010001&s=device_hms&lang=en")
        );
    }

    #[test]
    fn an_unlisted_code_gets_its_modules_message_or_the_printer_message() {
        let print = json!({"hms": [
            {"attr": 0x0700_8000, "code": 0x0002_0001},
            {"attr": 0x0500_0600, "code": 0x0002_0001},
            {"attr": 0x0300_9900, "code": 0x0002_0001},
        ]});
        let ids: Vec<String> = messages(print).into_iter().map(|(id, _)| id).collect();
        assert_eq!(
            ids,
            ["filament.unit_fault", "hardware.fault", "printer.message"]
        );
    }

    #[test]
    fn a_print_error_is_mapped_and_shown_without_a_link() {
        let raised = errors(&json!({"gcode_state": "PAUSE", "print_error": 0x0703_8011}));
        assert_eq!(raised[0].message, "filament.ran_out");
        assert_eq!(raised[0].code.as_deref(), Some("0703-8011"));
        assert_eq!(raised[0].link, None);
    }

    #[test]
    fn an_unlisted_print_error_follows_what_the_printer_did() {
        let failed = errors(&json!({"gcode_state": "FAILED", "print_error": 0x0300_9999}));
        assert_eq!(failed[0].message, "printer.failed");
        let paused = errors(&json!({"gcode_state": "PAUSE", "print_error": 0x0300_9999}));
        assert_eq!(paused[0].message, "printer.needs_person");
    }

    #[test]
    fn a_print_error_left_from_an_earlier_job_is_not_raised_while_printing() {
        let running = json!({"gcode_state": "RUNNING", "print_error": 0x0300_8016});
        assert!(errors(&running).is_empty());
        let idle = json!({"gcode_state": "IDLE", "print_error": 0x0300_8016});
        assert!(errors(&idle).is_empty());
    }

    #[test]
    fn a_cancelled_job_and_no_error_raise_nothing() {
        assert!(errors(&json!({"gcode_state": "FAILED", "print_error": 0x0300_400C})).is_empty());
        assert!(errors(&json!({"gcode_state": "FAILED", "print_error": "0300400C"})).is_empty());
        assert!(errors(&json!({"gcode_state": "RUNNING", "print_error": 0, "hms": []})).is_empty());
    }
}
