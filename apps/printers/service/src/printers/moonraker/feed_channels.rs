//! The Snapmaker U1's feed channels: `print_task_config` lists one entry per channel, and each is
//! an external holder of its own.

use serde_json::Value;

use crate::printers::status::Position;
use crate::printers::status::Slot;

/// Snapmaker reports one entry per feed channel in `print_task_config`.
pub(super) fn parse_slots(config: &Value) -> Vec<Slot> {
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
                external: true,
                ..Slot::default()
            }
        })
        .collect()
}

/// Each feed channel is an external holder of its own, "External 1" to "External 4" on a U1.
pub(super) fn positions(slots: &[Slot]) -> Vec<Position> {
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

    fn config() -> Value {
        serde_json::json!({
            "filament_exist": [true, false, true, true],
            "filament_type": ["PLA", "NONE", "NONE", "PETG"],
            "filament_color_rgba": ["FF8800FF", "FFFFFFFF", "00FF00FF", "zzzzzzzz"]
        })
    }

    #[test]
    fn each_feed_channel_is_an_external_holder_empty_or_not() {
        let placed = positions(&parse_slots(&config()));
        let holders: Vec<_> = placed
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
    fn an_empty_or_unnamed_channel_has_no_material_or_color() {
        let slots = parse_slots(&config());
        assert_eq!(slots[1].material, None);
        assert_eq!(slots[1].color, None, "an empty channel keeps no color");
        assert_eq!(slots[2].material, None, "NONE is not a material");
        assert_eq!(slots[2].color.as_deref(), Some("#00FF00"));
        assert_eq!(slots[3].color, None, "a color that is not hex is dropped");
        assert_eq!(slots[3].holder.as_deref(), Some("external:4"));
    }

    #[test]
    fn a_channel_without_a_type_or_color_entry_is_still_listed() {
        let slots = parse_slots(&serde_json::json!({"filament_exist": [true, true]}));
        assert_eq!(slots.len(), 2);
        assert!(
            slots
                .iter()
                .all(|slot| slot.loaded && slot.material.is_none())
        );
        assert_eq!(parse_slots(&serde_json::json!({})), []);
    }
}
