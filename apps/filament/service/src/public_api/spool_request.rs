//! What a client sends to add or edit a spool through the public API (ADR 0021), read into the
//! forms the app's own changes take. Every wrong value is named, at its JSON Pointer, in one 422.

use filament::details::Details;
use filament::details::Edits;
use filament::details::SizeKey;
use filament::details::hex_color;
use filament::spool::BoughtAs;
use filament::spool::Custom;
use filament::spool::NewSpools;
use rust_decimal::Decimal;
use serde_json::Map;
use serde_json::Value;
use serde_json::json;
use uuid::Uuid;

use super::problem::FieldError;
use super::units::celsius;
use super::units::density;
use super::units::grams;
use super::units::millimeters;

/// The members of a request's `filament`, each with the edit keys it sets.
const FILAMENT: [(&str, &[&str]); 8] = [
    ("brand", &["brand"]),
    ("name", &["filament.name"]),
    ("material", &["filament.material"]),
    ("color", &["color.name", "color.hex", "color.hexes"]),
    ("diameter", &["size.diameter"]),
    ("density", &["filament.density"]),
    ("nozzle_temperature", &["filament.nozzle"]),
    ("bed_temperature", &["filament.bed"]),
];

/// The range the spool shows for `temperature`, which a range naming one end keeps the other of.
fn kept<'a>(details: &'a Details, temperature: &str) -> Option<&'a filament::catalog::Range> {
    if temperature == "nozzle_temperature" {
        details.filament.nozzle.as_ref()
    } else {
        details.filament.bed.as_ref()
    }
}

/// Collects what is wrong with a request, by JSON Pointer.
#[derive(Default)]
pub struct Reading {
    pub errors: Vec<FieldError>,
}

impl Reading {
    pub fn wrong(&mut self, pointer: &str, detail: impl Into<String>) {
        self.errors.push(FieldError::body(pointer, detail.into()));
    }

    /// `object`'s members, naming any not in `known`.
    pub fn members<'a>(
        &mut self,
        object: &'a Value,
        pointer: &str,
        known: &[&str],
    ) -> Option<&'a Map<String, Value>> {
        let Some(members) = object.as_object() else {
            self.wrong(pointer, "Send an object.");
            return None;
        };
        for name in members
            .keys()
            .filter(|name| !known.contains(&name.as_str()))
        {
            self.wrong(
                &format!("{pointer}/{name}"),
                format!("This request takes no {name}."),
            );
        }
        Some(members)
    }

    /// A text value, `null` included when `nullable`; blank text is none.
    pub fn text(&mut self, value: &Value, pointer: &str, nullable: bool) -> Option<Value> {
        match value {
            Value::String(text) if text.trim().is_empty() && nullable => Some(Value::Null),
            Value::String(text) => Some(json!(text.trim())),
            Value::Null if nullable => Some(Value::Null),
            _ => {
                self.wrong(pointer, "Send text.");
                None
            }
        }
    }

    /// A weight in grams, kept to the milligram.
    pub fn grams(&mut self, value: Option<&Value>, pointer: &str) -> Option<Decimal> {
        let grams = grams(value, pointer)
            .map_err(|error| self.errors.push(error))
            .ok()?;
        let exact = Decimal::try_from(grams).map(|grams| grams.round_dp(3)).ok();
        if exact.is_none() {
            self.wrong(pointer, "The weight is too large.");
        }
        exact
    }

    /// A price: an amount as a decimal string and an ISO 4217 currency.
    pub fn price(&mut self, value: &Value, pointer: &str) -> Option<(Decimal, String)> {
        let amount = value["amount"].as_str().and_then(|text| text.parse().ok());
        let currency = value["currency"]
            .as_str()
            .filter(|code| code.len() == 3 && code.bytes().all(|byte| byte.is_ascii_uppercase()));
        if amount.is_none() {
            self.wrong(
                &format!("{pointer}/amount"),
                "Send the amount as a decimal string.",
            );
        }
        if currency.is_none() {
            self.wrong(
                &format!("{pointer}/currency"),
                "Send an ISO 4217 code, such as EUR.",
            );
        }
        Some((amount?, currency?.to_string()))
    }

    /// A date, such as `2026-11-30`.
    pub fn date(&mut self, date: &Value, pointer: &str) -> Option<chrono::NaiveDate> {
        let parsed = date.as_str().and_then(|date| date.parse().ok());
        if parsed.is_none() {
            self.wrong(pointer, "Send a date, such as 2026-11-30.");
        }
        parsed
    }

    /// The filament values `filament` sends, as the edit keys a spool's values use. A temperature
    /// range that names one end keeps the other from `now`, the values the spool shows.
    pub fn filament(&mut self, filament: &Value, now: Option<&Details>) -> Edits {
        let known: Vec<&str> = FILAMENT.iter().map(|(name, _)| *name).collect();
        let Some(members) = self.members(filament, "/filament", &known) else {
            return Edits::new();
        };
        let mut edits = Edits::new();
        for (name, keys) in FILAMENT {
            let Some(value) = members.get(name) else {
                continue;
            };
            let pointer = format!("/filament/{name}");
            if value.is_null() {
                edits.extend(keys.iter().map(|key| (key.to_string(), Value::Null)));
                continue;
            }
            let set: Option<Vec<(&str, Value)>> = match name {
                "brand" | "name" | "material" => self
                    .text(value, &pointer, false)
                    .map(|text| vec![(keys[0], text)]),
                "color" => self.color(value, &pointer),
                "diameter" => self.number(millimeters(Some(value), &pointer), keys[0], &pointer),
                "density" => self.number(density(Some(value), &pointer), keys[0], &pointer),
                temperature => {
                    let kept = now.and_then(|details| kept(details, temperature));
                    let range = self.range(value, &pointer, kept);
                    range.map(|range| vec![(keys[0], range)])
                }
            };
            for (key, value) in set.unwrap_or_default() {
                edits.insert(key.to_string(), value);
            }
        }
        edits
    }

    fn number(
        &mut self,
        read: Result<f64, FieldError>,
        key: &'static str,
        pointer: &str,
    ) -> Option<Vec<(&'static str, Value)>> {
        match read {
            Ok(number) if number > 0.0 => Some(vec![(key, json!(number))]),
            Ok(_) => {
                self.wrong(pointer, "Send more than 0.");
                None
            }
            Err(error) => {
                self.errors.push(error);
                None
            }
        }
    }

    /// A color: its hexes, the first of them its hex, and its name when sent.
    fn color(&mut self, color: &Value, pointer: &str) -> Option<Vec<(&'static str, Value)>> {
        self.members(color, pointer, &["name", "hex"])?;
        let hexes: Option<Vec<String>> = color["hex"].as_array().and_then(|hexes| {
            hexes
                .iter()
                .map(|hex| hex.as_str().and_then(|hex| hex_color(hex).ok()))
                .collect()
        });
        let hexes = hexes.filter(|hexes| !hexes.is_empty());
        let Some(hexes) = hexes else {
            self.wrong(
                &format!("{pointer}/hex"),
                "Send one hex color or more, such as [\"#4A4A4A\"].",
            );
            return None;
        };
        let many = if hexes.len() > 1 {
            hexes.clone()
        } else {
            Vec::new()
        };
        let mut set = vec![("color.hex", json!(hexes[0])), ("color.hexes", json!(many))];
        if let Some(name) = color.get("name") {
            set.push((
                "color.name",
                self.text(name, &format!("{pointer}/name"), false)?,
            ));
        }
        Some(set)
    }

    /// A temperature range in degrees Celsius; an end left out keeps `now`'s.
    fn range(
        &mut self,
        range: &Value,
        pointer: &str,
        now: Option<&filament::catalog::Range>,
    ) -> Option<Value> {
        self.members(range, pointer, &["min", "max"])?;
        let mut end = |name: &str, kept: Option<f64>| match range.get(name) {
            None | Some(Value::Null) => Some(kept),
            Some(value) => celsius(Some(value), &format!("{pointer}/{name}"))
                .map(|celsius| Some((celsius * 10.0).round() / 10.0))
                .map_err(|error| self.errors.push(error))
                .ok(),
        };
        let min = end("min", now.and_then(|range| range.min))?;
        let max = end("max", now.and_then(|range| range.max))?;
        if let (Some(min), Some(max)) = (min, max)
            && min > max
        {
            self.wrong(pointer, "The lowest temperature is above the highest.");
            return None;
        }
        Some(json!({ "min": min, "max": max }))
    }
}

/// The members of a new spool.
const NEW: [&str; 13] = [
    "color_id",
    "filament",
    "starting",
    "remaining",
    "empty_spool",
    "purchased_as",
    "price",
    "seller",
    "order_number",
    "purchase_date",
    "lot",
    "notes",
    "place",
];

/// A new spool as the app's add form takes it, without its place, which a move sets. `None` when
/// something is wrong, each thing named in `reading`.
pub fn new_spool(form: &Value, reading: &mut Reading) -> Option<NewSpools> {
    reading.members(form, "", &NEW)?;
    let starting = reading.grams(form.get("starting"), "/starting");
    let remaining = form
        .get("remaining")
        .and_then(|value| reading.grams(Some(value), "/remaining"));
    let empty = form
        .get("empty_spool")
        .and_then(|value| reading.grams(Some(value), "/empty_spool"));
    let bought_as: Option<BoughtAs> = serde_json::from_value(form["purchased_as"].clone()).ok();
    if bought_as.is_none() {
        reading.wrong("/purchased_as", "Send spool, cardboard or refill.");
    }
    let (color_id, custom) = what(form, reading);
    let price = form
        .get("price")
        .filter(|price| !price.is_null())
        .map(|price| reading.price(price, "/price"));
    let text = |name: &str, reading: &mut Reading| {
        let value = form.get(name)?;
        reading
            .text(value, &format!("/{name}"), true)?
            .as_str()
            .map(str::to_string)
    };
    let (seller, order_number, lot, notes) = (
        text("seller", reading),
        text("order_number", reading),
        text("lot", reading),
        text("notes", reading),
    );
    let bought_on = form
        .get("purchase_date")
        .filter(|date| !date.is_null())
        .and_then(|date| reading.date(date, "/purchase_date"));
    if !reading.errors.is_empty() {
        return None;
    }
    let (starting, bought_as) = (starting?, bought_as?);
    let size = custom.as_ref().map(|(_, diameter)| SizeKey {
        weight: f64::try_from(starting).unwrap_or_default(),
        diameter: *diameter,
        refill: bought_as == BoughtAs::Refill,
    });
    let (price, currency) = match price.flatten() {
        Some((amount, currency)) => (Some(amount), Some(currency)),
        None => (None, None),
    };
    Some(NewSpools {
        color_id,
        custom: custom.map(|(custom, _)| custom),
        to_choose: None,
        on_order: false,
        like: None,
        count: 1,
        starting_weight_grams: starting,
        bought_as,
        empty_spool_weight_grams: empty,
        place: None,
        position: None,
        price,
        currency,
        seller,
        order_number,
        bought_on,
        lot,
        nfc_tag: None,
        rfid_tag: None,
        remaining_weight_grams: remaining,
        size,
        notes,
    })
}

/// What the spool is: a catalog color, or filament values of its own with its diameter.
fn what(form: &Value, reading: &mut Reading) -> (Option<Uuid>, Option<(Custom, f64)>) {
    match (form.get("color_id"), form.get("filament")) {
        (Some(id), None) => {
            let id = id.as_str().and_then(|id| Uuid::parse_str(id).ok());
            if id.is_none() {
                reading.wrong("/color_id", "Send a catalog color's id.");
            }
            (id, None)
        }
        (None, Some(filament)) => (None, custom(filament, reading)),
        _ => {
            reading.wrong(
                "",
                "Send a catalog color_id, or filament details of its own, not both.",
            );
            (None, None)
        }
    }
}

/// A spool's own filament values, with its diameter, which its size needs. A brand left out is
/// "Unknown brand", and a color's name left out is its first hex, as an import names them.
fn custom(filament: &Value, reading: &mut Reading) -> Option<(Custom, f64)> {
    let mut values = reading.filament(filament, None);
    for (name, pointer) in [
        ("name", "/filament/name"),
        ("material", "/filament/material"),
        ("diameter", "/filament/diameter"),
    ] {
        if filament.get(name).is_none_or(Value::is_null) {
            reading.wrong(pointer, format!("A spool of its own needs its {name}."));
        }
    }
    if filament.get("color").is_none_or(Value::is_null) {
        reading.wrong("/filament/color", "A spool of its own needs its color.");
    }
    values
        .entry("brand".to_string())
        .or_insert_with(|| json!("Unknown brand"));
    if !values.contains_key("color.name") {
        let hex = values.get("color.hex").cloned().unwrap_or(Value::Null);
        values.insert("color.name".to_string(), hex);
    }
    let diameter = values.remove("size.diameter")?.as_f64()?;
    Some((Custom { from: None, values }, diameter))
}

#[cfg(test)]
mod tests;
