//! A spool in Spoolman's shape (ADR 0014), from what the public API reads about it. A missing value
//! is left out, times are UTC ending in `Z`, a color is hex without `#`, and each `extra` value is
//! a JSON-encoded string. Its filament and vendor are the spool's own values, numbered by
//! [`super::numbers`].

use chrono::DateTime;
use chrono::SecondsFormat;
use chrono::Utc;
use filament::details::Details;
use serde_json::Map;
use serde_json::Value;
use serde_json::json;

use super::numbers::Numbered;
use crate::public_api::hex_list;
use crate::public_api::spool_reads::Read;

/// Spoolman's longest name, material, location and lot.
const SHORT: usize = 64;

pub fn time(at: DateTime<Utc>) -> String {
    at.to_rfc3339_opts(SecondsFormat::Secs, true)
}

/// `text`, trimmed, cut to `limit` characters, or `None` when it is empty.
fn text(text: &str, limit: usize) -> Option<String> {
    let text = text.trim();
    (!text.is_empty()).then(|| text.chars().take(limit).collect())
}

/// The diameter bought, or else the filament's first, whichever is the first positive one.
fn diameter(bought: Option<f64>, filament: &[f64]) -> Option<f64> {
    let positive = |mm: &f64| *mm > 0.0;
    bought
        .filter(positive)
        .or_else(|| filament.first().copied().filter(positive))
}

/// The values a spool's filament shows, which number it; `None` while its diameter or density is
/// not known, since Spoolman's clients need both.
pub fn filament_key(read: &Read) -> Option<Value> {
    let details = read.row.details.0.shown()?;
    let diameter = diameter(details.size.diameter, &details.filament.diameters)?;
    let density = details.filament.density.filter(|density| *density > 0.0)?;
    let hexes: Vec<String> = hex_list(&details.color.hexes, details.color.hex.as_ref())
        .iter()
        .map(|hex| hex.trim_start_matches('#').to_uppercase())
        .collect();
    let low = |range: Option<filament::catalog::Range>| {
        range
            .and_then(|range| range.min.or(range.max))
            .map(|celsius| celsius.round() as i64)
    };
    Some(json!({
        "color_id": read.row.color_id,
        "brand": text(&details.brand, SHORT),
        "name": name(&details),
        "material": text(&details.filament.material, SHORT),
        "hexes": hexes,
        "diameter": diameter,
        "density": density,
        "weight": details.size.weight.filter(|grams| *grams > 0.0),
        "spool_weight": details.size.empty_spool_weight,
        "extruder": low(details.filament.nozzle),
        "bed": low(details.filament.bed),
    }))
}

/// Spoolman's filament name names its color too, such as "PLA Basic Jade White".
fn name(details: &Details) -> Option<String> {
    let both = format!(
        "{} {}",
        details.filament.name.trim(),
        details.color.name.trim()
    );
    text(&both, SHORT)
}

/// Inserts `value` under `name` unless it is null, as Spoolman leaves a missing value out.
fn put(object: &mut Map<String, Value>, name: &str, value: Value) {
    if !value.is_null() {
        object.insert(name.into(), value);
    }
}

/// The filament of `key`, numbered, with its vendor.
pub fn filament(key: &Value, filament: Numbered, vendor: Option<Numbered>) -> Value {
    let mut object = Map::new();
    put(&mut object, "id", json!(filament.number));
    put(&mut object, "registered", json!(time(filament.registered)));
    put(&mut object, "name", key["name"].clone());
    if let (Some(vendor), Some(brand)) = (vendor, key["brand"].as_str()) {
        let vendor = json!({
            "id": vendor.number,
            "registered": time(vendor.registered),
            "name": brand,
            "extra": {},
        });
        object.insert("vendor".into(), vendor);
    }
    for (ours, theirs) in [
        ("material", "material"),
        ("density", "density"),
        ("diameter", "diameter"),
        ("weight", "weight"),
        ("spool_weight", "spool_weight"),
        ("extruder", "settings_extruder_temp"),
        ("bed", "settings_bed_temp"),
    ] {
        put(&mut object, theirs, key[ours].clone());
    }
    let hexes: Vec<&str> = key["hexes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    match hexes.as_slice() {
        [] => {}
        [hex] => put(&mut object, "color_hex", json!(hex)),
        many => put(&mut object, "multi_color_hexes", json!(many.join(","))),
    }
    object.insert("extra".into(), json!({}));
    object.insert("tags".into(), json!([]));
    Value::Object(object)
}

/// Millimeters of filament `grams` make, at `density` g/cm³ and `diameter` mm.
pub fn length(grams: f64, density: f64, diameter: f64) -> f64 {
    let radius_cm = diameter / 20.0;
    let cubic_cm = grams / density;
    let millimeters = cubic_cm / (std::f64::consts::PI * radius_cm * radius_cm) * 10.0;
    (millimeters * 10.0).round() / 10.0
}

/// When a spool was first and last used, if it has been.
#[derive(Debug, Default, Clone, Copy)]
pub struct Used {
    pub first: Option<DateTime<Utc>>,
    pub last: Option<DateTime<Utc>>,
}

/// The spool, with `filament` already shaped.
pub fn spool(read: &Read, filament: Value, used: Used) -> Value {
    let row = &read.row;
    let remaining = row.remaining_grams.max(0.0);
    let used_grams = (row.starting_grams - remaining).max(0.0);
    let measure = |grams: f64| match (filament["density"].as_f64(), filament["diameter"].as_f64()) {
        (Some(density), Some(diameter)) => json!(length(grams, density, diameter)),
        _ => Value::Null,
    };
    let mut object = Map::new();
    object.insert("id".into(), json!(row.number));
    object.insert("registered".into(), json!(time(row.created_at)));
    put(&mut object, "first_used", json!(used.first.map(time)));
    put(&mut object, "last_used", json!(used.last.map(time)));
    put(
        &mut object,
        "price",
        json!(
            row.price
                .as_deref()
                .and_then(|price| price.parse::<f64>().ok())
        ),
    );
    object.insert("remaining_weight".into(), json!(remaining));
    object.insert("initial_weight".into(), json!(row.starting_grams));
    put(&mut object, "spool_weight", json!(row.empty_grams));
    object.insert("used_weight".into(), json!(used_grams));
    put(&mut object, "remaining_length", measure(remaining));
    put(&mut object, "used_length", measure(used_grams));
    put(
        &mut object,
        "location",
        json!(row.place_name.as_deref().and_then(|name| text(name, SHORT))),
    );
    put(
        &mut object,
        "lot_nr",
        json!(row.lot.as_deref().and_then(|lot| text(lot, SHORT))),
    );
    put(
        &mut object,
        "comment",
        json!(row.notes.as_deref().and_then(|notes| text(notes, 1024))),
    );
    object.insert("archived".into(), json!(row.archived_at.is_some()));
    object.insert(
        "extra".into(),
        json!({ "code": json!(row.code).to_string() }),
    );
    object.insert("tags".into(), tags(read));
    object.insert("filament".into(), filament);
    Value::Object(object)
}

/// The spool's own label, then each tag on it now.
fn tags(read: &Read) -> Value {
    let label = json!({ "uid": read.row.code, "format": "qr", "added": time(read.row.created_at) });
    let tags = read
        .tags
        .iter()
        .map(|tag| json!({ "uid": tag.value, "format": tag.kind, "added": time(tag.added_at) }));
    Value::Array(std::iter::once(label).chain(tags).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kilogram_of_pla_is_about_330_meters() {
        let meters = length(1000.0, 1.24, 1.75) / 1000.0;
        assert!((335.0..336.0).contains(&meters), "{meters}");
    }

    #[test]
    fn a_diameter_is_the_first_positive_one() {
        assert_eq!(diameter(Some(2.85), &[1.75]), Some(2.85));
        assert_eq!(diameter(Some(0.0), &[1.75, 2.85]), Some(1.75));
        assert_eq!(diameter(None, &[1.75]), Some(1.75));
        assert_eq!(diameter(Some(0.0), &[0.0]), None);
        assert_eq!(diameter(None, &[]), None);
    }

    #[test]
    fn times_end_in_z() {
        let at = DateTime::parse_from_rfc3339("2026-12-18T09:41:00.123+01:00")
            .unwrap()
            .to_utc();
        assert_eq!(time(at), "2026-12-18T08:41:00Z");
    }

    #[test]
    fn a_filament_leaves_out_what_is_not_known_and_names_one_color_or_several() {
        let numbered = Numbered {
            number: 4,
            registered: DateTime::UNIX_EPOCH,
        };
        let key = json!({
            "color_id": null, "brand": null, "name": "Galaxy Black", "material": "PLA",
            "hexes": ["1A1A1E"], "diameter": 1.75, "density": 1.24, "weight": null,
            "spool_weight": null, "extruder": 215, "bed": null,
        });
        let shaped = filament(&key, numbered, Some(numbered));
        assert_eq!(shaped["color_hex"], "1A1A1E");
        assert!(shaped.get("vendor").is_none(), "no brand, no vendor");
        assert!(shaped.get("weight").is_none() && shaped.get("settings_bed_temp").is_none());
        assert_eq!(shaped["settings_extruder_temp"], 215);
        let mut striped = key.clone();
        striped["hexes"] = json!(["FF0000", "00FF00"]);
        striped["brand"] = json!("Prusament");
        let shaped = filament(&striped, numbered, Some(numbered));
        assert_eq!(shaped["multi_color_hexes"], "FF0000,00FF00");
        assert!(shaped.get("color_hex").is_none());
        assert_eq!(shaped["vendor"]["name"], "Prusament");
    }
}
