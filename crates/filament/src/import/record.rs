//! One spool as a file describes it, whichever app the file came from.

use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::Serialize;

use crate::spool::BoughtAs;

/// A spool read from an export, before it is matched to the catalog or to a place. Text is
/// trimmed, and a blank value is `None`. Grams and money are exact decimals.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct ImportedSpool {
    /// The spool's ID in the app it came from: 3D Filament Profiles' short code (or the UUID
    /// `id` of an older export), or Spoolman's spool ID as text.
    pub source_id: String,
    /// The app's ID for the spool's filament: 3D Filament Profiles' `filament_id`, or
    /// Spoolman's `filament.id`. Spools with the same one are the same filament in that app.
    pub filament_source_id: Option<String>,
    /// Bambu Lab's filament ID, such as `GFA00`, when the file has one.
    pub bambu_filament_id: Option<String>,
    /// The maker, such as `Bambu Lab`.
    pub brand: Option<String>,
    /// The product, such as `PLA Basic`.
    pub product: Option<String>,
    /// The material, such as `PLA`.
    pub material: Option<String>,
    /// The color's name, such as `Black`, without the maker's code.
    pub color_name: Option<String>,
    /// The maker's code for the color, such as `10101` from `Black (10101)`.
    pub maker_color_code: Option<String>,
    /// The color as hex, such as `#000000`: one, or several in order for a multi-color filament.
    pub hexes: Vec<String>,
    /// Transmission distance, for HueForge.
    pub td: Option<Decimal>,
    pub diameter_mm: Option<Decimal>,
    pub density: Option<Decimal>,
    /// The filament on a full spool, in grams.
    pub net_weight_grams: Option<Decimal>,
    pub remaining_grams: Option<Decimal>,
    pub empty_spool_weight_grams: Option<Decimal>,
    /// How it was bought, when the file says.
    pub bought_as: Option<BoughtAs>,
    /// Where the file says the spool is, as its text. A printer or AMS name is kept as written.
    pub location: Option<String>,
    /// The file marks the spool used up, or archived.
    pub used_up: bool,
    pub price: Option<Decimal>,
    /// The currency's code as written, such as `USD`.
    pub currency: Option<String>,
    pub bought_on: Option<NaiveDate>,
    pub purchase_link: Option<String>,
    pub purchase_notes: Option<String>,
    /// The spool's own notes or comment.
    pub notes: Option<String>,
    pub last_dried_on: Option<NaiveDate>,
    pub nozzle_temp: Option<Decimal>,
    pub bed_temp: Option<Decimal>,
    /// Pressure advance (K).
    pub pressure_advance: Option<Decimal>,
    pub flow_ratio: Option<Decimal>,
    pub lot: Option<String>,
    /// NFC tag UIDs, as written.
    pub tag_uids: Vec<String>,
    /// Every other value the file has for the spool, as a label and its value, in file order.
    /// They go into the spool's notes as "Label: value" lines.
    pub extra: Vec<(String, String)>,
}
