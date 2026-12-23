//! Where a Bambu printer can hold a spool (ADR 0019): each tray of each AMS unit, with the unit's
//! id, serial and model, and each external holder, empty ones included.

use serde_json::Value;

use super::ams;
use super::bypass;
use crate::printers::status::Position;

/// An external holder as the report names it.
pub(super) struct External<'a> {
    /// Stable for the printer: `external` for the one `vt_tray`, `external:<id>` on an H2.
    pub key: String,
    pub label: String,
    pub spool: &'a Value,
}

/// The external holders. The H2 printers send each as `vir_slot`, 255 feeding the right
/// extruder and 254 the left; the others send one `vt_tray`. An H3C has none, for its `vir_slot`
/// entries are its AMS slots' bypass feeds, which `bypass` places in those slots.
pub(super) fn externals(print: &Value) -> Vec<External<'_>> {
    if bypass::has_bypass_feeds(print) {
        return Vec::new();
    }
    let Some(list) = print.get("vir_slot").and_then(Value::as_array) else {
        return print
            .get("vt_tray")
            .into_iter()
            .map(|spool| External {
                key: "external".to_string(),
                label: "External".to_string(),
                spool,
            })
            .collect();
    };
    list.iter()
        .enumerate()
        .map(|(index, spool)| {
            let id = match spool.get("id") {
                Some(Value::String(id)) => id.trim().to_string(),
                Some(Value::Number(id)) => id.to_string(),
                _ => (index + 1).to_string(),
            };
            let label = match id.as_str() {
                "255" => "External right".to_string(),
                "254" => "External left".to_string(),
                other => format!("External {other}"),
            };
            External {
                key: format!("external:{id}"),
                label,
                spool,
            }
        })
        .collect()
}

/// Every AMS position and external holder the report names.
pub(super) fn positions(print: &Value) -> Vec<Position> {
    let units = print
        .pointer("/ams/ams")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    let mut positions: Vec<Position> = units
        .iter()
        .flat_map(|unit| unit_positions(print, unit))
        .collect();
    positions.extend(externals(print).into_iter().map(|holder| Position {
        holder: holder.key,
        label: Some(holder.label),
        position: 1,
        slot: ams::slot(holder.spool),
        ..Position::default()
    }));
    positions
}

/// One AMS unit's trays. A unit without an id cannot be told apart, so it has none.
fn unit_positions(print: &Value, unit: &Value) -> Vec<Position> {
    let Some(id) = ams::unit_id(unit) else {
        return Vec::new();
    };
    let serial = ams::serial(unit);
    let trays = ams::trays_of(unit);
    let numbers: Vec<usize> = (0..trays.len())
        .map(|at| ams::number_at(trays, at))
        .collect();
    let position = |number: usize, slot| Position {
        holder: format!("ams:{id}"),
        unit_id: Some(id),
        unit_serial: serial.clone(),
        unit_model: Some(ams::kind(unit).to_string()),
        label: None,
        position: i32::try_from(number).unwrap_or(1),
        slot,
        note: bypass::note(print, unit, number),
    };
    let listed = trays
        .iter()
        .zip(&numbers)
        .map(|(tray, number)| position(*number, ams::tray_slot(print, unit, *number, tray)));
    let unlisted = ams::bypass_only(print, unit, &numbers)
        .into_iter()
        .map(|(number, spool)| position(number, spool));
    listed.chain(unlisted).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn each_ams_tray_is_a_position_with_its_units_id_serial_and_model() {
        let print = json!({"ams": {"ams": [
            {"id": "0", "info": "1003", "sn": "19C06A510600123", "tray": [
                {"id": "0", "tray_type": "PLA", "tray_color": "FF8800FF", "tray_uuid": "a1b2c3d4e5f60718293a4b5c6d7e8f90"},
                {"id": "1", "tray_type": ""}
            ]},
            {"id": "128", "sn": "  ", "tray": [{"id": "0", "tray_type": "PETG"}]}
        ]}});
        let positions = positions(&print);
        let first = &positions[0];
        assert_eq!(
            (first.holder.as_str(), first.unit_id, first.position),
            ("ams:0", Some(0), 1)
        );
        assert_eq!(first.unit_serial.as_deref(), Some("19C06A510600123"));
        assert_eq!(first.unit_model.as_deref(), Some("AMS 2 Pro"));
        assert_eq!(first.slot.color.as_deref(), Some("#FF8800"));
        assert!(first.slot.tag.is_some());
        assert!(!positions[1].slot.loaded);
        assert_eq!(positions[1].position, 2);
        let ht = &positions[2];
        assert_eq!(
            (ht.holder.as_str(), ht.unit_serial.as_deref()),
            ("ams:128", None),
            "a blank serial is no serial"
        );
        assert_eq!(ht.unit_model.as_deref(), Some("AMS HT"));
    }

    #[test]
    fn external_holders_are_listed_empty_or_not_with_stable_keys() {
        let h2 = json!({"vir_slot": [
            {"id": "255", "tray_type": ""},
            {"id": "254", "tray_type": "PETG", "tray_color": "00AE42FF"}
        ]});
        let named: Vec<_> = positions(&h2)
            .into_iter()
            .map(|position| {
                (
                    position.holder,
                    position.label.unwrap(),
                    position.slot.loaded,
                )
            })
            .collect();
        assert_eq!(
            named,
            [
                (
                    "external:255".to_string(),
                    "External right".to_string(),
                    false
                ),
                (
                    "external:254".to_string(),
                    "External left".to_string(),
                    true
                ),
            ]
        );
        let x1c = positions(&json!({"vt_tray": {"id": "254", "tray_type": ""}}));
        assert_eq!(x1c.len(), 1);
        assert_eq!(
            (x1c[0].holder.as_str(), x1c[0].label.as_deref()),
            ("external", Some("External"))
        );
        assert!(positions(&json!({})).is_empty());
    }
}
