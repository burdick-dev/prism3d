//! An H3C's bypass feeds. It has nine PrintTools and one AMS 3H, and AMS slot N feeds PrintTool N,
//! either through the AMS feeder or through that slot's own bypass port. The `vir_slot` entries
//! with ids 247 to 255 are those bypass ports, `256 - N` for slot N, not holders of their own as
//! an H2D's 254 and 255 are.
//!
//! A `vir_slot` entry keeps the last spool's data after it is unloaded, so it says nothing about
//! what is loaded. Each tool's `device.nozzle.info[].snow` does: `(32 << 8) | (N - 1)` for the AMS
//! feeder, `(256 - N) << 8` for a bypass with filament in it, and `((256 - N) << 8) | 0xFF` for a
//! bypass chosen with nothing loaded.

use serde_json::Value;

use super::ams;
use super::device::bits;
use crate::printers::status::Slot;

/// The first nozzle id of the nine tools, which are `device.nozzle.info` ids 16 to 24.
const FIRST_TOOL: u64 = 16;
/// The lowest bypass id, tool 9's, and the highest an H3C's slots use that an H2D's holders do not.
const LOWEST: i64 = 247;
const HIGHEST_OF_SLOTS_ONLY: i64 = 253;

fn spool_id(spool: &Value) -> Option<i64> {
    match spool.get("id")? {
        Value::String(id) => id.trim().parse().ok(),
        Value::Number(id) => id.as_i64(),
        _ => None,
    }
}

/// Whether the report is an H3C's: some `vir_slot` entry is a slot's bypass, an id an H2D's
/// left and right holders (254 and 255) never reach below.
pub(super) fn has_bypass_feeds(print: &Value) -> bool {
    print
        .get("vir_slot")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(spool_id)
        .any(|id| (LOWEST..=HIGHEST_OF_SLOTS_ONLY).contains(&id))
}

/// Whether tool `number` (from 1) is fed from its bypass with filament in it.
fn loaded_from_bypass(print: &Value, number: usize) -> bool {
    let bypass = 256 - number as u64;
    print
        .pointer("/device/nozzle/info")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|tool| tool.get("id").and_then(bits) == Some(FIRST_TOOL + number as u64 - 1))
        .filter_map(|tool| tool.get("snow").and_then(bits))
        .any(|snow| snow >> 8 == bypass && snow & 0xFF == 0)
}

/// The note on an H3C's PrintTool 1: the report names slot 1's bypass and the one external holder
/// both 255, so it cannot say which of them holds the spool that feeds it.
pub(super) const MAY_BE_ON_EXTERNAL_HOLDER: &str = "may_be_on_external_holder";

/// The note on AMS slot `number` of `unit`, when the report cannot settle where its spool is.
pub(super) fn note(print: &Value, unit: &Value, number: usize) -> Option<String> {
    (number == 1 && has_bypass_feeds(print) && ams::is_first_ams_3h(print, unit))
        .then(|| MAY_BE_ON_EXTERNAL_HOLDER.to_string())
}

/// The spool in AMS slot `number`'s bypass, when its tool is fed from it. The printer may keep no
/// data for such a spool, as a 2.85 mm one has no RFID tag, so it is loaded all the same.
pub(super) fn spool_in_bypass(print: &Value, number: usize) -> Option<Slot> {
    if !(1..=9).contains(&number) || !loaded_from_bypass(print, number) {
        return None;
    }
    let id = 256 - i64::try_from(number).ok()?;
    let entry = print
        .get("vir_slot")?
        .as_array()?
        .iter()
        .find(|spool| spool_id(spool) == Some(id));
    let slot = entry.map(ams::slot).unwrap_or_default();
    Some(Slot {
        loaded: true,
        ..slot
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::super::ams::filament;
    use super::super::positions::{externals, positions};
    use super::*;

    /// An H3C's report as the printer sent it, as far as slots go: nine tools whose `snow` says
    /// what feeds them (tool 8, the 2.85 mm one, from its bypass with filament in it, tools 2, 4,
    /// 6 and 9 from a bypass with nothing in it, the rest from the AMS feeder), nine empty bypass
    /// entries, and an AMS 3H with spools in slots 1 to 5 and 7.
    fn h3c() -> Value {
        let snows = [8192, 65279, 8194, 64767, 8196, 64255, 8198, 63488, 63487];
        let nozzles: Vec<Value> = snows
            .iter()
            .enumerate()
            .map(|(index, snow)| json!({"id": 16 + index, "snow": snow, "type": "HS01"}))
            .collect();
        let bypasses: Vec<Value> = (247..=255)
            .map(|id| json!({"id": id.to_string(), "tray_type": "", "tray_color": "00000000"}))
            .collect();
        let trays: Vec<Value> = (0..9)
            .map(|id| {
                if [0, 1, 2, 3, 4, 6].contains(&id) {
                    json!({"id": id.to_string(), "tray_type": "PLA", "tray_color": "FFFFFFFF", "remain": 90})
                } else {
                    json!({"id": id.to_string()})
                }
            })
            .collect();
        json!({
            "device": {"nozzle": {"info": nozzles}},
            "vir_slot": bypasses,
            "ams": {"ams": [{"id": "32", "tray": trays}]}
        })
    }

    #[test]
    fn an_h3c_has_one_ams_with_nine_positions_and_no_external_holders() {
        let print = h3c();
        assert!(has_bypass_feeds(&print));
        assert!(externals(&print).is_empty());
        let (units, slots) = filament(&print);
        let slots = slots.unwrap();
        assert_eq!((units.len(), slots.len()), (1, 9));
        assert!(
            slots
                .iter()
                .all(|slot| !slot.external && slot.holder.is_none())
        );
        assert_eq!(positions(&print).len(), 9);
    }

    #[test]
    fn a_spool_with_no_data_in_a_bypass_is_loaded_in_its_slot() {
        let slots = filament(&h3c()).1.unwrap();
        let eighth = &slots[7];
        assert_eq!(eighth.index, 8);
        assert!(eighth.loaded);
        assert_eq!(
            (eighth.material.as_deref(), eighth.tag.as_ref()),
            (None, None)
        );
        assert!(
            !slots[8].loaded,
            "tool 9's bypass is chosen with nothing in it"
        );
    }

    #[test]
    fn a_tool_fed_from_a_bypass_with_nothing_in_it_leaves_its_ams_spool_where_it_is() {
        let slots = filament(&h3c()).1.unwrap();
        assert_eq!(slots[1].material.as_deref(), Some("PLA"));
        assert_eq!(slots[3].material.as_deref(), Some("PLA"));
    }

    #[test]
    fn a_spool_in_a_bypass_is_in_its_slots_position_with_its_data() {
        let mut print = h3c();
        print["device"]["nozzle"]["info"][2]["snow"] = json!(253 << 8);
        print["vir_slot"][6] = json!({"id": "253", "tray_type": "PETG", "tray_color": "00AE42FF", "remain": 80,
            "tray_uuid": "a1b2c3d4e5f60718293a4b5c6d7e8f90"});
        let slots = filament(&print).1.unwrap();
        let third = &slots[2];
        assert_eq!(
            (third.material.as_deref(), third.color.as_deref()),
            (Some("PETG"), Some("#00AE42"))
        );
        assert!(third.tag.is_some());
        let position = &positions(&print)[2];
        assert_eq!(
            (position.position, position.slot.material.as_deref()),
            (3, Some("PETG"))
        );
    }

    #[test]
    fn a_bypass_entry_kept_from_an_earlier_spool_places_nothing() {
        let mut print = h3c();
        // Tool 4 is fed from the AMS feeder again, and its bypass remembers PETG.
        print["device"]["nozzle"]["info"][3]["snow"] = json!(8195);
        print["vir_slot"][3] = json!({"id": "252", "tray_type": "PETG", "tray_color": "00AE42FF"});
        let slots = filament(&print).1.unwrap();
        assert_eq!(slots[3].material.as_deref(), Some("PLA"));
        // And one chosen with nothing loaded.
        print["device"]["nozzle"]["info"][5]["snow"] = json!((250 << 8) | 0xFF);
        print["vir_slot"][5] = json!({"id": "250", "tray_type": "ABS"});
        assert!(!filament(&print).1.unwrap()[5].loaded);
    }

    #[test]
    fn an_h2d_keeps_its_left_and_right_holders() {
        let print = json!({"vir_slot": [{"id": "255", "tray_type": ""}, {"id": "254", "tray_type": "PETG"}]});
        assert!(!has_bypass_feeds(&print));
        assert_eq!(externals(&print).len(), 2);
    }

    #[test]
    fn a_tray_without_an_id_is_the_slot_its_place_in_the_list_gives_it() {
        let mut print = h3c();
        for tray in print["ams"]["ams"][0]["tray"].as_array_mut().unwrap() {
            tray.as_object_mut().unwrap().remove("id");
        }
        assert!(filament(&print).1.unwrap()[7].loaded);
        assert!(positions(&print)[7].slot.loaded);
    }

    #[test]
    fn only_the_first_ams_3h_takes_the_bypass_spools() {
        let mut print = h3c();
        let second = print["ams"]["ams"][0].clone();
        print["ams"]["ams"].as_array_mut().unwrap().push(second);
        print["ams"]["ams"][1]["id"] = json!("33");
        let slots = filament(&print).1.unwrap();
        assert!(slots[7].loaded && !slots[16].loaded);
    }

    #[test]
    fn a_bypass_spool_whose_tray_the_report_leaves_out_is_still_in_its_slot() {
        let mut print = h3c();
        print["ams"]["ams"][0]["tray"].as_array_mut().unwrap().pop();
        print["ams"]["ams"][0]["tray"].as_array_mut().unwrap().pop();
        // Tool 8 is fed from its bypass, and the AMS lists no tray 8 or 9.
        let slots = filament(&print).1.unwrap();
        assert_eq!(slots.len(), 9);
        assert!(slots[7].loaded && slots[7].index == 8);
        assert!(!slots[8].loaded && slots[8].index == 9);
        let positions = positions(&print);
        assert_eq!(positions.len(), 9);
        assert!(positions[7].slot.loaded && positions[7].position == 8);
        assert!(!positions[8].slot.loaded && positions[8].position == 9);
    }

    #[test]
    fn only_an_h3c_tool_ones_position_has_a_note() {
        let print = h3c();
        let notes: Vec<_> = positions(&print).iter().map(|p| p.note.clone()).collect();
        assert_eq!(notes[0].as_deref(), Some(MAY_BE_ON_EXTERNAL_HOLDER));
        assert!(notes[1..].iter().all(Option::is_none));
        let h2d = json!({"ams": {"ams": [{"id": "0", "tray": [{"id": "0"}]}]}, "vir_slot": [{"id": "255"}, {"id": "254"}]});
        assert!(positions(&h2d).iter().all(|p| p.note.is_none()));
    }
}
