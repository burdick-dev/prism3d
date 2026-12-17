//! The person's choices from the four import steps, as the import takes them. Each is keyed by
//! the preview's own keys, and each left out takes the preview's default.

use std::collections::BTreeMap;

use rust_decimal::Decimal;
use serde::Deserialize;
use serde::Deserializer;
use serde::de::Error;
use uuid::Uuid;

use crate::import::plan::Value;

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Choices {
    /// Step 1: the currency of prices the file gives without one, such as `USD`.
    #[serde(default)]
    pub currency: Option<String>,
    /// Step 1: whether spools the file marks used up come in, used up. Yes when left out.
    #[serde(default = "yes")]
    pub used_up: bool,
    /// Step 2, by the filament's `key`: a catalog color, a custom spool, or not imported. Left
    /// out, a matched filament takes its match and any other comes in as a custom spool.
    #[serde(default)]
    pub filaments: BTreeMap<String, FilamentChoice>,
    /// Step 2's Values that differ, by the filament's `key` and then the value's `field`: the
    /// value chosen, one of the preview's choices. Left out, the preselected one.
    #[serde(default)]
    pub differences: BTreeMap<String, BTreeMap<String, Value>>,
    /// Step 2's refills, by their `empty_grams`. Left out, a weight goes on your first reusable
    /// spool type of that weight, else on a new one named for it.
    #[serde(default)]
    pub refills: Vec<RefillChoice>,
    /// Step 3, by the location's `text`. Left out, a location that is yours goes there and any
    /// other comes in not placed.
    #[serde(default)]
    pub places: BTreeMap<String, PlaceChoice>,
    /// Step 3: where spools of locations on a printer go. Left out, the preview's
    /// `printer_destination`.
    #[serde(default)]
    pub on_printer: Option<PrinterChoice>,
    /// Step 4: the source ids of likely duplicates the person unticked.
    #[serde(default)]
    pub skip: Vec<String>,
}

fn yes() -> bool {
    true
}

/// A filament's choice. The key present decides which.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(untagged)]
pub enum FilamentChoice {
    /// Any color the catalog has.
    Color { color_id: String },
    /// A custom spool: from the catalog filament when the preview found only that, else from the
    /// file's values.
    Custom { custom: Yes },
    /// Leave the filament's spools out of the import.
    Skip { skip: Yes },
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct RefillChoice {
    /// The weight, as the preview's `refills` give it; null for refills with none.
    pub empty_grams: Option<Decimal>,
    #[serde(flatten)]
    pub holder: HolderChoice,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(untagged)]
pub enum HolderChoice {
    /// One of your reusable spool types of that weight.
    Yours { reusable_spool_id: Uuid },
    /// A new reusable spool type of that weight.
    New { name: String },
}

/// A location's choice. The key present decides which.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(untagged)]
pub enum PlaceChoice {
    /// One of your shelves, cabinets or dryers, by its code.
    Yours { place: String },
    /// A new shelf, named `name` or as the file names it.
    Create {
        create: Yes,
        #[serde(default)]
        name: Option<String>,
    },
    /// Not placed.
    NotPlaced { not_placed: Yes },
}

/// Where spools the file puts on a printer go: one of your shelves, cabinets or dryers, or not
/// placed. Never a printer, an AMS or an external holder.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(untagged)]
pub enum PrinterChoice {
    Yours { place: String },
    NotPlaced { not_placed: Yes },
}

/// A choice's flag, such as `"create": true`. A choice is made by sending it, so `false` is
/// refused rather than read as the choice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Yes;

impl<'de> Deserialize<'de> for Yes {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        bool::deserialize(deserializer)?
            .then_some(Self)
            .ok_or_else(|| D::Error::custom("a choice is made with true; leave it out instead"))
    }
}
