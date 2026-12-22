//! The filament catalog: filament details from the Open Filament Database, trimmed when the
//! image is built (`scripts/filaments.ts`). A slot is matched by the printer maker's filament id,
//! then its color to the nearest named color of that filament. Without a catalog file the
//! details show only what the printer reports.

use std::collections::HashMap;
use std::path::Path;

use serde::Deserialize;

use super::material_readings::{Filament, NozzleInfo, Slot};

// Keep the bundle's existing RUST_LOG filters for catalog startup diagnostics.
const LOG_TARGET: &str = "prism3d::printers::filaments";

/// Read-only catalog used to describe the materials a printer reports.
#[derive(Debug, Default)]
pub struct Catalog {
    by_bambu_id: HashMap<String, Entry>,
}

#[derive(Debug, Deserialize)]
struct File {
    version: String,
    filaments: Vec<Entry>,
}

#[derive(Debug, Deserialize)]
struct Entry {
    brand: String,
    name: String,
    bambu: Option<String>,
    density: Option<f64>,
    nozzle: Option<[f64; 2]>,
    bed: Option<[f64; 2]>,
    colors: Vec<(String, String)>,
}

/// How far, in RGB, a slot's color may be from a named color and still take its name. Printers
/// report the spool's color as written on its tag, which can differ slightly from the catalog.
const SAME_COLOR: u32 = 32;

impl Catalog {
    /// Reads the catalog, or returns an empty one when there is none or it cannot be read.
    pub fn load(path: &Path) -> Self {
        match std::fs::read_to_string(path) {
            Ok(text) => Self::parse(&text).unwrap_or_else(|error| {
                tracing::warn!(target: LOG_TARGET, path = %path.display(), %error, "filament catalog unreadable");
                Self::default()
            }),
            Err(_) => {
                tracing::info!(target: LOG_TARGET, path = %path.display(), "no filament catalog; details show what printers report");
                Self::default()
            }
        }
    }

    /// Indexes a catalog by the printer maker's filament ID.
    ///
    /// # Errors
    ///
    /// Returns a JSON error if the catalog is not in the expected format.
    fn parse(text: &str) -> Result<Self, serde_json::Error> {
        let file: File = serde_json::from_str(text)?;
        tracing::info!(target: LOG_TARGET, version = %file.version, filaments = file.filaments.len(), "filament catalog loaded");
        let by_bambu_id = file
            .filaments
            .into_iter()
            .filter_map(|entry| Some((entry.bambu.clone()?, entry)))
            .collect();
        Ok(Self { by_bambu_id })
    }

    /// Names the filament loaded in a nozzle by its id, such as "PLA Basic", when the catalog
    /// knows it. The printer's material, such as "PLA", stays otherwise.
    pub fn name_nozzle(&self, nozzle: &mut NozzleInfo) {
        let entry = nozzle
            .filament_id
            .as_deref()
            .and_then(|id| self.by_bambu_id.get(id));
        if let Some(entry) = entry {
            nozzle.filament = Some(entry.name.clone());
        }
    }

    /// Fills in what the catalog knows about a slot's filament, keeping what the printer said.
    pub fn describe(&self, slot: &mut Slot) {
        let Some(filament) = slot.filament.as_mut() else {
            return;
        };
        let Some(entry) = filament
            .id
            .as_deref()
            .and_then(|id| self.by_bambu_id.get(id))
        else {
            return;
        };
        fill(filament, entry, slot.color.as_deref());
    }
}

/// Fills only what the printer left out. A range is filled only when the printer gave neither
/// end, so a printer's own end is never paired with the catalog's into a range that runs
/// backwards. `cataloged` is set only when the catalog added something.
fn fill(filament: &mut Filament, entry: &Entry, color: Option<&str>) {
    let before = filament.clone();
    filament.brand.get_or_insert_with(|| entry.brand.clone());
    filament.name.get_or_insert_with(|| entry.name.clone());
    if filament.color_name.is_none() {
        filament.color_name = color.and_then(|color| nearest(&entry.colors, color));
    }
    if let Some([low, high]) = entry.nozzle
        && filament.nozzle_min.is_none()
        && filament.nozzle_max.is_none()
    {
        (filament.nozzle_min, filament.nozzle_max) = (Some(low), Some(high));
    }
    if let Some([low, high]) = entry.bed
        && filament.bed_min.is_none()
        && filament.bed_max.is_none()
    {
        (filament.bed_min, filament.bed_max) = (Some(low), Some(high));
    }
    filament.density = filament.density.or(entry.density);
    filament.cataloged |= *filament != before;
}

/// The name of the color nearest `color`, if one is close enough.
fn nearest(colors: &[(String, String)], color: &str) -> Option<String> {
    let target = rgb(color)?;
    colors
        .iter()
        .filter_map(|(name, hex)| Some((distance(rgb(hex)?, target), name)))
        .filter(|(distance, _)| *distance <= SAME_COLOR * SAME_COLOR)
        .min_by_key(|(distance, _)| *distance)
        .map(|(_, name)| name.clone())
}

fn rgb(hex: &str) -> Option<[i32; 3]> {
    let hex = hex.trim_start_matches('#');
    let channel = |at: usize| i32::from_str_radix(hex.get(at..at + 2)?, 16).ok();
    Some([channel(0)?, channel(2)?, channel(4)?])
}

fn distance(a: [i32; 3], b: [i32; 3]) -> u32 {
    a.iter()
        .zip(b)
        .map(|(x, y)| (x - y).unsigned_abs().pow(2))
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    const CATALOG: &str = r##"{"version": "2026.12.06", "attribution": "", "filaments": [
        {"brand": "Bambu Lab", "name": "PLA Basic", "material": "PLA", "bambu": "GFA00", "density": 1.24,
         "nozzle": [190, 230], "bed": [35, 45],
         "colors": [["Cobalt Blue", "#0056B8"], ["Blue", "#0A2989"], ["Black", "#000000"]]}
    ]}"##;

    fn slot(id: &str, color: &str, filament: Filament) -> Slot {
        Slot {
            index: 1,
            loaded: true,
            material: Some("PLA".to_string()),
            color: Some(color.to_string()),
            filament: Some(Filament {
                id: Some(id.to_string()),
                ..filament
            }),
            ..Slot::default()
        }
    }

    #[test]
    fn a_bambu_spool_gains_its_brand_color_name_and_temperatures() {
        let catalog = Catalog::parse(CATALOG).unwrap();
        let mut spool = slot("GFA00", "#0258B5", Filament::default());
        catalog.describe(&mut spool);
        let filament = spool.filament.unwrap();
        assert!(filament.cataloged);
        assert_eq!(filament.brand.as_deref(), Some("Bambu Lab"));
        assert_eq!(filament.name.as_deref(), Some("PLA Basic"));
        assert_eq!(filament.color_name.as_deref(), Some("Cobalt Blue"));
        assert_eq!(
            (filament.nozzle_min, filament.nozzle_max),
            (Some(190.0), Some(230.0))
        );
        assert_eq!(
            (filament.bed_min, filament.bed_max, filament.density),
            (Some(35.0), Some(45.0), Some(1.24))
        );
    }

    #[test]
    fn the_printers_own_values_win_and_a_color_too_far_off_stays_unnamed() {
        let catalog = Catalog::parse(CATALOG).unwrap();
        let printer_said = Filament {
            name: Some("PLA Basic (tag)".to_string()),
            nozzle_min: Some(200.0),
            ..Filament::default()
        };
        let mut spool = slot("GFA00", "#FF8800", printer_said);
        catalog.describe(&mut spool);
        let filament = spool.filament.unwrap();
        assert_eq!(filament.name.as_deref(), Some("PLA Basic (tag)"));
        assert_eq!(
            (filament.nozzle_min, filament.nozzle_max),
            (Some(200.0), None)
        );
        assert_eq!(filament.color_name, None);
    }

    #[test]
    fn an_unknown_id_or_no_catalog_leaves_the_slot_as_reported() {
        let mut unknown = slot("GFL99", "#000000", Filament::default());
        Catalog::parse(CATALOG).unwrap().describe(&mut unknown);
        assert!(!unknown.filament.as_ref().unwrap().cataloged);
        let mut spool = slot("GFA00", "#000000", Filament::default());
        Catalog::load(Path::new("/nonexistent/filaments.json")).describe(&mut spool);
        assert_eq!(
            spool.filament.unwrap(),
            Filament {
                id: Some("GFA00".to_string()),
                ..Filament::default()
            }
        );
    }

    #[test]
    fn an_unreadable_catalog_can_be_replaced_with_a_valid_one() {
        use std::io::Write;

        let mut bad = tempfile::NamedTempFile::new().unwrap();
        bad.write_all(b"{").unwrap();
        let mut valid = tempfile::NamedTempFile::new().unwrap();
        valid.write_all(CATALOG.as_bytes()).unwrap();

        let mut spool = slot("GFA00", "#0056B8", Filament::default());
        Catalog::load(bad.path()).describe(&mut spool);
        assert!(!spool.filament.as_ref().unwrap().cataloged);
        Catalog::load(valid.path()).describe(&mut spool);
        assert_eq!(spool.filament.unwrap().name.as_deref(), Some("PLA Basic"));
    }

    #[test]
    fn a_printer_minimum_above_the_catalog_maximum_never_makes_a_backwards_range() {
        let catalog = Catalog::parse(CATALOG).unwrap();
        let hot = Filament {
            nozzle_min: Some(240.0),
            ..Filament::default()
        };
        let mut spool = slot("GFA00", "#0056B8", hot);
        catalog.describe(&mut spool);
        let filament = spool.filament.unwrap();
        assert_eq!(
            (filament.nozzle_min, filament.nozzle_max),
            (Some(240.0), None)
        );
        assert_eq!(
            (filament.bed_min, filament.bed_max),
            (Some(35.0), Some(45.0))
        );
    }

    #[test]
    fn a_filament_the_printer_fully_described_is_not_credited_to_the_catalog() {
        let catalog = Catalog::parse(CATALOG).unwrap();
        let complete = Filament {
            name: Some("PLA Basic".to_string()),
            color_name: Some("Cobalt Blue".to_string()),
            brand: Some("Bambu Lab".to_string()),
            nozzle_min: Some(190.0),
            nozzle_max: Some(230.0),
            bed_min: Some(35.0),
            bed_max: Some(45.0),
            density: Some(1.24),
            ..Filament::default()
        };
        let mut spool = slot("GFA00", "#0056B8", complete);
        catalog.describe(&mut spool);
        assert!(!spool.filament.unwrap().cataloged);
    }

    #[test]
    fn a_nozzles_filament_is_named_by_its_id_when_the_catalog_knows_it() {
        let catalog = Catalog::parse(CATALOG).unwrap();
        let mut known = NozzleInfo {
            filament: Some("PLA".to_string()),
            filament_id: Some("GFA00".to_string()),
            ..NozzleInfo::default()
        };
        catalog.name_nozzle(&mut known);
        assert_eq!(known.filament.as_deref(), Some("PLA Basic"));
        let mut generic = NozzleInfo {
            filament: Some("PETG".to_string()),
            filament_id: Some("GFG99".to_string()),
            ..NozzleInfo::default()
        };
        catalog.name_nozzle(&mut generic);
        assert_eq!(generic.filament.as_deref(), Some("PETG"));
    }
}
