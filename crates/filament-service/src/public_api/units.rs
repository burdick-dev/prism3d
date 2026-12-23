//! Amounts in the public API: every one an object with its unit (ADR 0021). Answers are in `g`,
//! `mm`, `C`, `min` and `g/cm3` unless the client names its own with `?units=`, such as
//! `weight:oz,temperature:F`.

use serde_json::Value;
use serde_json::json;

use super::problem::FieldError;
use crate::number::whole;

/// The units a client asked to be answered in, one for each kind of quantity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Units {
    weight: &'static str,
    length: &'static str,
    temperature: &'static str,
    duration: &'static str,
}

impl Default for Units {
    fn default() -> Self {
        Self {
            weight: "g",
            length: "mm",
            temperature: "C",
            duration: "min",
        }
    }
}

/// The unit `name` among `choices`, as the program spells it.
fn one_of(name: &str, choices: &[&'static str]) -> Option<&'static str> {
    choices.iter().copied().find(|choice| *choice == name)
}

impl Units {
    /// The units in `?units=`, or what is wrong with it. Nothing named is the defaults.
    pub fn parse(value: Option<&str>) -> Result<Self, FieldError> {
        let Some(value) = value else {
            return Ok(Self::default());
        };
        Self::named(value).map_err(|pair| {
            FieldError::parameter(
                "units",
                format!(
                    "{pair} is not a unit. Name a kind and its unit, such as weight:oz, \
                     length:m, temperature:F or duration:h."
                ),
            )
        })
    }

    /// The units `value` names, over the defaults, or the first of its pairs that is not a kind
    /// and one of its units.
    fn named(value: &str) -> Result<Self, &str> {
        let mut units = Self::default();
        for pair in value.split(',') {
            let (kind, unit) = pair.split_once(':').ok_or(pair)?;
            let chosen = match kind {
                "weight" => one_of(unit, &["g", "kg", "oz", "lb"]).map(|unit| units.weight = unit),
                "length" => one_of(unit, &["mm", "m", "ft"]).map(|unit| units.length = unit),
                "temperature" => one_of(unit, &["C", "F"]).map(|unit| units.temperature = unit),
                "duration" => one_of(unit, &["min", "h"]).map(|unit| units.duration = unit),
                _ => None,
            };
            chosen.ok_or(pair)?;
        }
        Ok(units)
    }

    /// A weight stored in grams.
    pub fn weight(self, grams: f64) -> Value {
        let value = match self.weight {
            "kg" => grams / 1000.0,
            "oz" => grams / 28.349_523_125,
            "lb" => grams / 453.592_37,
            _ => grams,
        };
        amount(value, self.weight)
    }

    /// A length stored in millimeters.
    pub fn length(self, millimeters: f64) -> Value {
        let value = match self.length {
            "m" => millimeters / 1000.0,
            "ft" => millimeters / 304.8,
            _ => millimeters,
        };
        amount(value, self.length)
    }

    /// A temperature stored in degrees Celsius.
    pub fn temperature(self, celsius: f64) -> Value {
        let value = match self.temperature {
            "F" => celsius * 9.0 / 5.0 + 32.0,
            _ => celsius,
        };
        amount(value, self.temperature)
    }

    /// A duration stored in minutes.
    pub fn duration(self, minutes: f64) -> Value {
        let value = match self.duration {
            "h" => minutes / 60.0,
            _ => minutes,
        };
        amount(value, self.duration)
    }

    /// A density, always in g/cm³.
    pub fn density(self, grams_per_cubic_centimeter: f64) -> Value {
        amount(grams_per_cubic_centimeter, "g/cm3")
    }
}

/// A unit a request may send, with what converts it to the stored unit.
type Unit = (&'static str, fn(f64) -> f64);

/// A weight a request sends, such as `{"value": 1, "unit": "kg"}`, in grams; or what is wrong with
/// it, at the JSON Pointer `pointer`. A request may send any unit of weight.
pub fn grams(weight: Option<&Value>, pointer: &str) -> Result<f64, FieldError> {
    let units: &[Unit] = &[
        ("g", |g| g),
        ("kg", |kg| kg * 1000.0),
        ("oz", |oz| oz * 28.349_523_125),
        ("lb", |lb| lb * 453.592_37),
    ];
    read(
        weight,
        pointer,
        ("weight", "g, kg, oz or lb", "120, \"unit\": \"g"),
        units,
    )
}

/// A length a request sends, in millimeters.
pub fn millimeters(length: Option<&Value>, pointer: &str) -> Result<f64, FieldError> {
    let units: &[Unit] = &[
        ("mm", |mm| mm),
        ("m", |m| m * 1000.0),
        ("ft", |ft| ft * 304.8),
    ];
    read(
        length,
        pointer,
        ("length", "mm, m or ft", "1.75, \"unit\": \"mm"),
        units,
    )
}

/// A temperature a request sends, in degrees Celsius.
pub fn celsius(temperature: Option<&Value>, pointer: &str) -> Result<f64, FieldError> {
    let units: &[Unit] = &[("C", |c| c), ("F", |f| (f - 32.0) * 5.0 / 9.0)];
    read(
        temperature,
        pointer,
        ("temperature", "C or F", "210, \"unit\": \"C"),
        units,
    )
}

/// A duration a request sends, in minutes.
pub fn minutes(duration: Option<&Value>, pointer: &str) -> Result<f64, FieldError> {
    let units: &[Unit] = &[("min", |min| min), ("h", |h| h * 60.0)];
    read(
        duration,
        pointer,
        ("duration", "min or h", "240, \"unit\": \"min"),
        units,
    )
}

/// A density a request sends, in g/cm³.
pub fn density(density: Option<&Value>, pointer: &str) -> Result<f64, FieldError> {
    let units: &[Unit] = &[("g/cm3", |d| d)];
    read(
        density,
        pointer,
        ("density", "g/cm3", "1.24, \"unit\": \"g/cm3"),
        units,
    )
}

/// A quantity a request sends, converted by the function of its unit among `units`. `what` names
/// the kind of quantity, its units in words, and an example for the refusal.
fn read(
    quantity: Option<&Value>,
    pointer: &str,
    (kind, named, example): (&str, &str, &str),
    units: &[Unit],
) -> Result<f64, FieldError> {
    converted(quantity, units).map_err(|wrong| {
        let detail = match wrong {
            Wrong::Missing => format!("Send a {kind}, such as {{\"value\": {example}\"}}."),
            Wrong::Value => format!("A {kind}'s value is a number."),
            Wrong::Unit => format!("A {kind}'s unit is {named}."),
        };
        FieldError::body(pointer, detail)
    })
}

/// What is wrong with a quantity a request sends.
#[derive(Debug, PartialEq, Eq)]
enum Wrong {
    /// It was left out.
    Missing,
    /// Its value is not a finite number.
    Value,
    /// Its unit is not one of those offered.
    Unit,
}

/// A quantity a request sends, converted by the function of its unit among `units`.
fn converted(quantity: Option<&Value>, units: &[Unit]) -> Result<f64, Wrong> {
    let quantity = quantity.ok_or(Wrong::Missing)?;
    let value = quantity["value"]
        .as_f64()
        .filter(|value| value.is_finite())
        .ok_or(Wrong::Value)?;
    let unit = quantity["unit"].as_str().unwrap_or_default();
    let (_, convert) = units
        .iter()
        .find(|(name, _)| *name == unit)
        .ok_or(Wrong::Unit)?;
    Ok(convert(value))
}

/// An amount, kept to six significant digits so a conversion does not answer
/// 0.30000000000000004, and a small one, such as a diameter in meters, keeps its digits.
fn amount(value: f64, unit: &str) -> Value {
    json!({ "value": significant(value), "unit": unit })
}

fn significant(value: f64) -> f64 {
    if value == 0.0 || !value.is_finite() {
        return value;
    }
    // A float's exponent always fits an i32, so the value is never answered as it came.
    whole::<i32>(value.abs().log10().ceil()).map_or(value, |magnitude| {
        let scale = 10f64.powi(6 - magnitude);
        (value * scale).round() / scale
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::Units;
    use super::Wrong;

    #[test]
    fn answers_are_in_the_defaults_unless_the_client_names_its_units() {
        let units = Units::default();
        assert_eq!(units.length(1.75), json!({ "value": 1.75, "unit": "mm" }));
        assert_eq!(
            units.temperature(205.0),
            json!({ "value": 205.0, "unit": "C" })
        );
        assert_eq!(
            units.duration(240.0),
            json!({ "value": 240.0, "unit": "min" })
        );
        assert_eq!(
            units.density(1.24),
            json!({ "value": 1.24, "unit": "g/cm3" })
        );

        let named = Units::parse(Some("temperature:F,length:m,duration:h,weight:oz")).unwrap();
        assert_eq!(
            named.temperature(205.0),
            json!({ "value": 401.0, "unit": "F" })
        );
        assert_eq!(named.length(1750.0), json!({ "value": 1.75, "unit": "m" }));
        assert_eq!(named.length(1.75), json!({ "value": 0.00175, "unit": "m" }));
        assert_eq!(named.length(0.0), json!({ "value": 0.0, "unit": "m" }));
        assert_eq!(
            named.length(0.1 + 0.2),
            json!({ "value": 0.0003, "unit": "m" })
        );
        assert_eq!(named.duration(90.0), json!({ "value": 1.5, "unit": "h" }));
        let feet = Units::parse(Some("length:ft")).unwrap().length(304.8);
        assert_eq!(feet, json!({ "value": 1.0, "unit": "ft" }));
        assert_eq!(Units::parse(None).unwrap(), Units::default());
    }

    #[test]
    fn a_requests_weight_is_read_in_grams_from_any_unit_of_weight() {
        let read = |weight: serde_json::Value| super::grams(Some(&weight), "/remaining");
        assert_eq!(read(json!({ "value": 120, "unit": "g" })), Ok(120.0));
        assert_eq!(read(json!({ "value": 1.5, "unit": "kg" })), Ok(1500.0));
        assert_eq!(read(json!({ "value": 2, "unit": "lb" })), Ok(907.184_74));
        for wrong in [
            json!({ "value": 1, "unit": "m" }),
            json!({ "value": "1", "unit": "g" }),
            json!({ "unit": "g" }),
            json!(120),
        ] {
            let error = read(wrong.clone()).unwrap_err();
            assert_eq!(error.pointer, "#/remaining", "{wrong}");
        }
        assert_eq!(
            super::grams(None, "/remaining").unwrap_err().pointer,
            "#/remaining"
        );
    }

    #[test]
    fn a_requests_length_temperature_and_density_are_read_in_the_stored_units() {
        let length = json!({ "value": 0.00175, "unit": "m" });
        assert!((super::millimeters(Some(&length), "/d").unwrap() - 1.75).abs() < 1e-9);
        let hot = json!({ "value": 410, "unit": "F" });
        assert_eq!(super::celsius(Some(&hot), "/t"), Ok(210.0));
        let density = json!({ "value": 1.24, "unit": "g/cm3" });
        assert_eq!(super::density(Some(&density), "/d"), Ok(1.24));
        let wrong = json!({ "value": 1.24, "unit": "kg/m3" });
        let error = super::density(Some(&wrong), "/filament/density").unwrap_err();
        assert_eq!(error.pointer, "#/filament/density");
        assert_eq!(error.detail, "A density's unit is g/cm3.");
        assert_eq!(super::celsius(None, "/t").unwrap_err().pointer, "#/t");
    }

    #[test]
    fn a_quantity_is_refused_for_being_left_out_or_for_its_value_or_for_its_unit() {
        let units: &[super::Unit] = &[("C", |c| c), ("F", |f| (f - 32.0) * 5.0 / 9.0)];
        let read = |quantity: Option<serde_json::Value>| super::converted(quantity.as_ref(), units);
        assert_eq!(read(None), Err(Wrong::Missing));
        assert_eq!(
            read(Some(json!({ "value": "hot", "unit": "C" }))),
            Err(Wrong::Value)
        );
        assert_eq!(
            read(Some(json!({ "value": 210, "unit": "K" }))),
            Err(Wrong::Unit)
        );
        assert_eq!(read(Some(json!({ "value": 212, "unit": "F" }))), Ok(100.0));
    }

    #[test]
    fn a_weight_is_in_grams_unless_another_unit_is_named() {
        assert_eq!(
            Units::default().weight(812.4),
            json!({ "value": 812.4, "unit": "g" })
        );
        let weight = |unit: &str, grams: f64| {
            Units::parse(Some(&format!("weight:{unit}")))
                .unwrap()
                .weight(grams)
        };
        assert_eq!(weight("kg", 1000.0), json!({ "value": 1.0, "unit": "kg" }));
        assert_eq!(
            weight("oz", 28.349_523_125),
            json!({ "value": 1.0, "unit": "oz" })
        );
        assert_eq!(
            weight("lb", 1000.0),
            json!({ "value": 2.20462, "unit": "lb" })
        );
    }

    #[test]
    fn a_unit_that_is_not_offered_is_named_in_the_refusal() {
        for wrong in ["temperature:K", "speed:mm", "weight", "", "length:mm,"] {
            let error = Units::parse(Some(wrong)).unwrap_err();
            assert_eq!(error.pointer, "#/units", "{wrong}");
        }
        assert_eq!(
            Units::named("weight:oz,temperature:K,speed:mm"),
            Err("temperature:K")
        );
    }
}
