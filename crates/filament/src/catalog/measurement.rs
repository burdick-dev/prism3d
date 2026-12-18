//! A data sheet result as the catalog gives it.

use serde::Deserialize;
use serde::Serialize;

use super::Source;

/// One result from a data sheet, such as tensile strength along X-Y.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Measurement {
    /// Such as `tensile_strength` or `vicat_softening`.
    pub property: String,
    /// `XY`, `Z`, or `None` when the sheet does not say.
    pub direction: Option<String>,
    /// What the sheet gives: a value, a range or a bound.
    #[serde(flatten)]
    pub amount: Amount,
    pub unit: String,
    /// The test standard, such as `ISO 527`.
    pub standard: Option<String>,
    /// The catalog this result came from. A filament's results can come from more than one: each
    /// property and direction is taken from the catalog that wins it.
    pub source: Source,
}

/// What a result gives: one value, or the ends of a range or a bound, with how the pieces it was
/// measured on were made.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Amount {
    /// The one result the sheet gives; `None` when it gives only a range or a bound.
    pub value: Option<f64>,
    pub plus_minus: Option<f64>,
    /// The lowest the sheet gives, for a range or a lower bound such as `> 30`.
    pub low: Option<f64>,
    /// The highest the sheet gives, for a range or an upper bound such as `< 35`.
    pub high: Option<f64>,
    /// The sheet gives the value as approximate, such as `~1.24`.
    pub approximate: bool,
    /// How the test pieces were made, for a result that depends on it; `None` when the sheet does
    /// not say, or for a property of the plastic itself, such as density.
    pub made: Option<Made>,
}

impl Amount {
    /// Why the amount is not one a result can have, in words: it has neither a value nor a range
    /// or bound, or its lowest is above its highest.
    pub fn fault(&self) -> Option<String> {
        if self.value.is_none() && self.low.is_none() && self.high.is_none() {
            return Some("needs a value, a range or a bound".to_string());
        }
        match (self.low, self.high) {
            (Some(low), Some(high)) if low > high => {
                Some(format!("has its lowest, {low}, above its highest, {high}"))
            }
            _ => None,
        }
    }
}

/// How the pieces a result was measured on were made.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Made {
    /// Printed, as a person's own parts are.
    Printed,
    /// Injection moulded.
    Moulded,
    /// Printed, then annealed.
    Annealed,
}

impl Made {
    /// How the catalog's `id` says the pieces were made; `None` for a way this Prism3D does not
    /// know, which opening the catalog refuses.
    pub fn of(id: &str) -> Option<Self> {
        match id {
            "printed" => Some(Self::Printed),
            "moulded" => Some(Self::Moulded),
            "annealed" => Some(Self::Annealed),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Amount;

    #[test]
    fn an_amount_needs_a_value_or_a_range_lowest_first() {
        let value = Amount {
            value: Some(52.0),
            ..Amount::default()
        };
        assert_eq!(value.fault(), None);
        let bound = Amount {
            low: Some(30.0),
            ..Amount::default()
        };
        assert_eq!(bound.fault(), None);
        let range = Amount {
            low: Some(30.0),
            high: Some(36.0),
            ..Amount::default()
        };
        assert_eq!(range.fault(), None);
        let reversed = Amount {
            low: Some(36.0),
            high: Some(30.0),
            ..Amount::default()
        };
        assert_eq!(
            reversed.fault().as_deref(),
            Some("has its lowest, 36, above its highest, 30")
        );
        assert_eq!(
            Amount::default().fault().as_deref(),
            Some("needs a value, a range or a bound")
        );
    }
}
