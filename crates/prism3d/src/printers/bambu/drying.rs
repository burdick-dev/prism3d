//! What a Bambu AMS that dries reports about drying (#12), read as Bambu Studio reads it
//! (`DevFilaSystem.cpp`, a behaviour reference only).
//!
//! - The AMS 2 Pro and the AMS HT report on the unit: `info` bits 4 to 7 are the drying status,
//!   and `dry_setting.dry_temperature` the temperature it is set to. A run dries every position.
//! - The AMS 3H reports none of that on the unit. Each `zone_info` entry reports it for its zone,
//!   and only the zone with exactly two `zone_slots` dries; the other repeats a lagging timer. Its
//!   `zone_slots` count from 0, so a real H3C's `[5, 7]` are positions 6 and 8.
//!
//! The status is 0 off, 1 checking, 2 drying, 3 cooling, 4 stopping, 5 error, 6 heating out of
//! control, and 7 a factory test. 1, 2, 5 and 6 are a run going on; 0, 3 and 4 are none, so a run
//! ends at the first report of any of them. A 7, or no status, says nothing either way. A run never
//! ends on `dry_time`, the minutes left, which can freeze or read garbage.
//!
//! Inferred, not seen: no published AMS 3H report taken while drying exists, so the order of its
//! statuses through a finish or a stop is taken from Bambu Studio and the AMS 2 Pro, and is to be
//! checked against a recorded run on an H3C.

use serde_json::Value;

use super::ams;
use super::device::number;
use crate::numbers;
use crate::printers::status::UnitDrying;

/// Each AMS that dries, with what it reports about drying.
pub(super) fn drying(print: &Value) -> Vec<UnitDrying> {
    let list = print
        .pointer("/ams/ams")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    ams::names(list)
        .into_iter()
        .zip(list)
        .filter_map(|(name, unit)| unit_drying(name, unit))
        .collect()
}

fn unit_drying(name: String, unit: &Value) -> Option<UnitDrying> {
    let id = ams::unit_id(unit)?;
    let (reporter, positions) = match ams::kind(unit) {
        "AMS 3H" => {
            let zone = drying_zone(unit)?;
            let slots = zone.get("zone_slots").and_then(Value::as_array)?;
            let positions = slots
                .iter()
                .filter_map(|slot| slot.as_i64().and_then(|n| i32::try_from(n + 1).ok()))
                .collect();
            (zone, positions)
        }
        "AMS 2 Pro" | "AMS HT" => (unit, tray_positions(unit)),
        _ => return None,
    };
    Some(UnitDrying {
        holder: format!("ams:{id}"),
        unit_id: Some(id),
        unit_serial: ams::serial(unit),
        unit_name: name,
        active: active(reporter),
        temperature: set_temperature(reporter),
        positions,
    })
}

/// An AMS 3H's drying zone: the one with exactly two `zone_slots`.
fn drying_zone(unit: &Value) -> Option<&Value> {
    unit.get("zone_info")?.as_array()?.iter().find(|zone| {
        zone.get("zone_slots")
            .and_then(Value::as_array)
            .map(Vec::len)
            == Some(2)
    })
}

/// Every tray position of the unit, from 1.
fn tray_positions(unit: &Value) -> Vec<i32> {
    let trays = unit.get("tray").and_then(Value::as_array);
    trays
        .into_iter()
        .flatten()
        .enumerate()
        .filter_map(|(index, tray)| i32::try_from(ams::tray_number(tray).unwrap_or(index + 1)).ok())
        .collect()
}

/// Whether a run is going on, from bits 4 to 7 of `info`.
fn active(reporter: &Value) -> Option<bool> {
    match (ams::info(reporter)? >> 4) & 0xF {
        1 | 2 | 5 | 6 => Some(true),
        0 | 3 | 4 => Some(false),
        _ => None,
    }
}

/// The temperature the run is set to; Bambu sends -1 for none.
fn set_temperature(reporter: &Value) -> Option<i32> {
    let celsius = reporter
        .pointer("/dry_setting/dry_temperature")
        .and_then(number)?;
    (1.0..=200.0)
        .contains(&celsius)
        .then(|| numbers::truncated(celsius.round()))
        .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// An H3C's AMS 3H as a real capture shows its zones, with the drying zone set to `zone`.
    fn h3c(zone: Value) -> Value {
        let mut drying = json!({"zone_id": 0, "zone_slots": [5, 7], "dry_time": 715_827});
        super::super::report::merge(&mut drying, zone);
        json!({"ams": {"ams": [{"id": "32", "sn": "3H0000000000001", "tray": [], "zone_info": [
            drying,
            {"zone_id": 1, "zone_slots": [0, 1, 2, 3, 4, 6, 8], "info": "20", "dry_setting": {"dry_temperature": 65}}
        ]}]}})
    }

    #[test]
    fn an_ams_3h_dries_only_the_two_positions_of_its_drying_zone() {
        let units = drying(&h3c(
            json!({"info": "21", "dry_setting": {"dry_temperature": 55}}),
        ));
        assert_eq!(
            units,
            [UnitDrying {
                holder: "ams:32".to_string(),
                unit_id: Some(32),
                unit_serial: Some("3H0000000000001".to_string()),
                unit_name: "AMS 3H".to_string(),
                active: Some(true),
                temperature: Some(55),
                positions: vec![6, 8],
            }],
            "the other zone's status and temperature are not the run's"
        );
    }

    #[test]
    fn the_status_bits_start_end_or_say_nothing_about_a_run() {
        let status = |info: &str| drying(&h3c(json!({ "info": info })))[0].active;
        for going in ["10", "26", "50", "60"] {
            assert_eq!(status(going), Some(true), "{going}");
        }
        for stopped in ["00", "30", "46"] {
            assert_eq!(status(stopped), Some(false), "{stopped}");
        }
        assert_eq!(status("70"), None, "a factory test");
        assert_eq!(drying(&h3c(json!({})))[0].active, None, "no status");
        assert_eq!(drying(&h3c(json!({})))[0].temperature, None);
        let unset = drying(&h3c(json!({"dry_setting": {"dry_temperature": -1}})));
        assert_eq!(unset[0].temperature, None, "-1 is no setting");
    }

    #[test]
    fn an_ams_2_pro_or_ht_dries_every_position_and_other_units_do_not_dry() {
        let print = json!({"ams": {"ams": [
            {"id": "0", "info": "1023", "dry_setting": {"dry_temperature": 65.0}, "tray": [
                {"id": "0"}, {"id": "1"}, {"id": "2"}, {"id": "3"}
            ]},
            {"id": "128", "info": "1004", "tray": [{"id": "0"}]},
            {"id": "1", "info": "2002", "tray": [{"id": "0"}]},
            {"id": "2", "info": "1001", "tray": [{"id": "0"}]}
        ]}});
        let units = drying(&print);
        let read: Vec<_> = units
            .iter()
            .map(|unit| {
                (
                    unit.unit_name.as_str(),
                    unit.active,
                    unit.temperature,
                    unit.positions.clone(),
                )
            })
            .collect();
        assert_eq!(
            read,
            [
                ("AMS 2 Pro", Some(true), Some(65), vec![1, 2, 3, 4]),
                ("AMS HT", Some(false), None, vec![1]),
            ]
        );
    }

    #[test]
    fn an_ams_3h_without_a_drying_zone_reports_no_drying() {
        let print = json!({"ams": {"ams": [{"id": "32", "info": "1006", "tray": [], "zone_info": [
            {"zone_id": 1, "zone_slots": [0, 1, 2], "info": "21"}
        ]}]}});
        assert!(drying(&print).is_empty());
    }
}
