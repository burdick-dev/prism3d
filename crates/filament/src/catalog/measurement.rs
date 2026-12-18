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
    pub unit: String,
    /// The test standard, such as `ISO 527`.
    pub standard: Option<String>,
    /// The catalog this result came from. A filament's results can come from more than one: each
    /// property and direction is taken from the catalog that wins it.
    pub source: Source,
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
