//! Printer-reported nozzle and slot data, including fields the catalog can
//! fill in when building the fleet view.

use serde::{Deserialize, Serialize};

/// What a printer says about one nozzle. Each part is `None` when it is not reported.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct NozzleInfo {
    /// Millimeters.
    pub diameter: Option<f64>,
    /// Such as "Hardened steel".
    pub material: Option<String>,
    /// "Standard" or "High flow".
    pub flow: Option<String>,
    /// Percent of expected life; above 100 means past it.
    pub wear: Option<f64>,
    pub max_temp: Option<f64>,
    pub serial: Option<String>,
    /// The loaded filament's material, such as "PLA", or its name from the catalog.
    pub filament: Option<String>,
    /// The printer maker's id for the loaded filament, such as Bambu's `GFA00`.
    pub filament_id: Option<String>,
    /// The loaded filament's color, as `#RRGGBB`.
    pub filament_color: Option<String>,
}

impl NozzleInfo {
    /// Fills what this nozzle leaves out from `other`, keeping what it already says.
    pub fn fill_from(&mut self, other: &NozzleInfo) {
        let fill = |mine: &mut Option<f64>, theirs: Option<f64>| *mine = mine.or(theirs);
        fill(&mut self.diameter, other.diameter);
        fill(&mut self.wear, other.wear);
        fill(&mut self.max_temp, other.max_temp);
        for (mine, theirs) in [
            (&mut self.material, &other.material),
            (&mut self.flow, &other.flow),
            (&mut self.serial, &other.serial),
            (&mut self.filament, &other.filament),
            (&mut self.filament_id, &other.filament_id),
            (&mut self.filament_color, &other.filament_color),
        ] {
            if mine.is_none() {
                mine.clone_from(theirs);
            }
        }
    }
}

/// One reported filament slot, including external spool holders.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Slot {
    /// The slot's number within its unit, from 1.
    pub index: usize,
    pub loaded: bool,
    pub material: Option<String>,
    pub color: Option<String>,
    /// The slot's unit, by its place in the printer details' list of units. `None` for a
    /// printer without units, and for an external spool on one that has them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<usize>,
    /// A spool fed from outside any unit, such as a Bambu external spool.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub external: bool,
    /// The external holder's key, so the filament service can name the place it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub holder: Option<String>,
    /// The printer cannot say whether the holder has filament in it, as a Prusa printer cannot, so
    /// it shows as empty until a spool is assigned.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unreported: bool,
    /// How much filament is left, in percent, when the printer knows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remaining: Option<f64>,
    /// What the printer says about the filament, such as from a Bambu RFID tag.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filament: Option<Filament>,
    /// The spool's RFID tag, when the printer read one. The filament service links spools by it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tag: Option<SlotTag>,
}

/// An RFID tag a printer read on a spool, named as the filament service stores it: `kind` is
/// the maker's tag kind, such as `bambu_rfid`, and `value` what identifies the spool.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlotTag {
    pub kind: String,
    pub value: String,
}

/// Details from a printer's filament report or the catalog.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Filament {
    /// The product, such as "PLA Basic".
    pub name: Option<String>,
    pub color_name: Option<String>,
    /// The printer maker's own filament id, such as Bambu's `GFA00`.
    pub id: Option<String>,
    pub nozzle_min: Option<f64>,
    pub nozzle_max: Option<f64>,
    /// Pressure advance.
    pub k: Option<f64>,
    pub brand: Option<String>,
    pub bed_min: Option<f64>,
    pub bed_max: Option<f64>,
    /// Grams per cubic centimeter.
    pub density: Option<f64>,
    /// Whether the filament catalog filled in any of this. The printer's own values win.
    pub cataloged: bool,
}
