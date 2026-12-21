//! What a printer reports, in terms that do not depend on its protocol.

use serde::Deserialize;
use serde::Serialize;

use super::errors::Raised;

#[derive(Debug, Clone, PartialEq)]
pub struct PrinterStatus {
    pub state: String,
    pub job_state: Option<String>,
    pub job_name: Option<String>,
    /// The printer's own id for the current job, when it gives one: Moonraker's history job id,
    /// PrusaLink's job id, or Bambu's subtask id. It tells a reprint of the same file apart.
    pub job_id: Option<String>,
    pub job_progress: Option<f64>,
    /// Positive extrusion reported for this job, never inferred from time,
    /// heater state, file progress or planned material.
    pub filament_flowed: bool,
    /// Seconds the current job has spent printing, as Klipper reports it.
    pub print_duration: Option<f64>,
    /// The printer's own estimate of the seconds left in the job, when it gives one.
    pub remaining_seconds: Option<f64>,
    /// `None` means this poll did not read the heaters, so the stored values stay.
    pub readings: Option<Readings>,
    /// The errors the printer reports, in Prism3D's terms, read from the same answer as the job
    /// state. A printer that does not answer reports none, and the stored ones stay.
    pub errors: Vec<Raised>,
}

impl PrinterStatus {
    /// A poll the printer did not answer: it says nothing new.
    pub fn unavailable() -> Self {
        Self {
            state: "unavailable".to_string(),
            job_state: None,
            job_name: None,
            job_id: None,
            job_progress: None,
            filament_flowed: false,
            print_duration: None,
            remaining_seconds: None,
            readings: Some(Readings::default()),
            errors: Vec::new(),
        }
    }
}

impl Readings {
    pub(super) fn card_details(&self) -> Details {
        Details {
            bed_target: self.bed_target,
            ..self.details.clone()
        }
    }

    /// On a printer whose feed channels each serve one toolhead, such as the U1, puts each loaded
    /// channel's material and color on its toolhead's nozzle.
    pub fn feed_toolheads_from_slots(&mut self) {
        let Some(slots) = self.slots.as_ref() else {
            return;
        };
        for (toolhead, slot) in self.toolheads.iter_mut().zip(slots) {
            if !slot.loaded {
                continue;
            }
            let nozzle = toolhead.nozzle.get_or_insert_with(NozzleInfo::default);
            nozzle.filament = slot.material.clone();
            nozzle.filament_color = slot.color.clone();
        }
    }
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

impl PrinterStatus {
    /// Puts each nozzle on the heater with its label, filling only what the poll left out.
    pub fn fit_nozzles(&mut self, nozzles: &[(String, NozzleInfo)]) {
        let Some(readings) = self.readings.as_mut() else {
            return;
        };
        for toolhead in &mut readings.toolheads {
            if let Some((_, nozzle)) = nozzles.iter().find(|(label, _)| *label == toolhead.label) {
                match toolhead.nozzle.as_mut() {
                    Some(polled) => polled.fill_from(nozzle),
                    None => toolhead.nozzle = Some(nozzle.clone()),
                }
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Readings {
    /// Private Prusa hardware digest from the authenticated connection, never part of card details.
    pub hardware: Option<[u8; 32]>,
    /// Private observation from the U1 product report; not proof of account access.
    pub snapmaker_hardware: Option<[u8; 32]>,
    /// The active toolhead, or the only one.
    pub nozzle: Option<f64>,
    pub bed: Option<f64>,
    pub chamber: Option<f64>,
    pub bed_target: Option<f64>,
    pub chamber_target: Option<f64>,
    pub toolheads: Vec<Toolhead>,
    /// `None` when the printer does not report what is loaded.
    pub slots: Option<Vec<Slot>>,
    /// Every place the printer can hold a spool, empty ones included, for the filament service.
    /// The card does not show these. `None` when the printer does not report its holders.
    pub positions: Option<Vec<Position>>,
    /// The positions the printer says feed its current job, with what the slicer planned to use
    /// from each. Empty when it does not say.
    pub feeds: Vec<Feed>,
    /// Each filament unit that can dry and what it reports about drying, for the drying runs
    /// recorded for the filament service. Empty when the printer has none.
    pub drying: Vec<UnitDrying>,
    /// Whether the chamber light is on. `None` when the printer has no light it reports.
    pub light: Option<bool>,
    pub details: Details,
}

/// More of what a printer reports, for the card's detail. Each part is empty or `None` when the
/// printer does not report it, and the card leaves that part out.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Details {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub firmware_version: Option<String>,
    /// Printer configuration, not the transport in use or proof of reachability.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub configured_mode: Option<ConfiguredMode>,
    pub layer: Option<u32>,
    pub total_layers: Option<u32>,
    pub plate: Option<u32>,
    /// The reported bed target in °C. Zero means off, not an unknown target.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bed_target: Option<f64>,
    pub fans: Vec<Fan>,
    /// The nozzles a printer reports apart from its heaters, such as a Bambu nozzle rack.
    pub nozzles: Vec<Nozzle>,
    /// Filament units, such as Bambu AMS units. Slots name their unit by its place here.
    pub units: Vec<Unit>,
    pub door_open: Option<bool>,
    pub wifi_dbm: Option<i32>,
    /// A Bambu H2 or H3 printer's air duct, which switches between cooling and heating.
    pub air_duct: Option<AirDuct>,
    /// What the jog controls need, on a printer Prism3D can jog and home.
    pub motion: Option<Motion>,
    /// The step a printer is on before its first layer, such as "Auto bed levelling", on a
    /// printer that reports one.
    pub preparing: Option<String>,
    /// Which of the planned preparation steps that is, and how many there are, as `[2, 4]` for
    /// "Step 2 of 4", on a printer that lists them.
    pub preparing_step: Option<(u32, u32)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ConfiguredMode {
    Cloud,
    Lan,
}

/// Where the toolhead may move, as the printer reports it.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Motion {
    /// The axes the printer has homed, of `x`, `y`, and `z`.
    pub homed: String,
    /// The toolhead's X, Y, and Z in millimeters, when the printer reports it.
    pub position: Option<[f64; 3]>,
    /// The lowest and highest X, Y, and Z the toolhead may reach, when the printer reports them.
    pub minimum: Option<[f64; 3]>,
    pub maximum: Option<[f64; 3]>,
    /// Whether the active nozzle is hot enough to extrude.
    pub can_extrude: bool,
    /// The nozzle temperature extruding needs, when known.
    pub extrude_from: Option<f64>,
    /// The step sizes, in millimeters, the printer takes for one move.
    pub steps: Vec<f64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AirDuct {
    /// The current mode: 0 is cooling and 1 heating.
    pub mode: u8,
    /// The modes a person may switch to.
    pub modes: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Fan {
    pub label: String,
    pub percent: f64,
    /// The name Prism3D sets this fan's speed by; none for a fan the firmware runs itself, such
    /// as a hotend or controller fan.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Nozzle {
    pub label: String,
    pub diameter: Option<f64>,
    /// The color of the filament loaded in it, as `#RRGGBB`.
    pub color: Option<String>,
    pub active: bool,
    /// `in_use`, `mounted`, or `docked`, when the printer says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(default)]
    pub info: NozzleInfo,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Unit {
    pub name: String,
    /// The printer's own id for the unit, such as Bambu's AMS id, so the filament service can name
    /// the place it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<u32>,
    /// Relative humidity inside the unit, in percent.
    pub humidity: Option<f64>,
    pub temperature: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Toolhead {
    pub label: String,
    pub temperature: Option<f64>,
    pub target: Option<f64>,
    pub active: bool,
    /// The nozzle on this heater, when the printer describes it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nozzle: Option<NozzleInfo>,
}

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

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Slot {
    /// The slot's number within its unit, from 1.
    pub index: usize,
    pub loaded: bool,
    pub material: Option<String>,
    pub color: Option<String>,
    /// The slot's unit, by its place in `Details::units`. `None` for a printer without units,
    /// and for an external spool on one that has them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<usize>,
    /// A spool fed from outside any unit, such as a Bambu external spool.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub external: bool,
    /// The external holder it is on, keyed as `Position::holder`, so the filament service can name
    /// the place it is.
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

/// One place a printer can hold a spool, as the printer service records it for the filament
/// service (ADR 0019): a position in an AMS unit, or an external holder, empty or not.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Position {
    /// Stable for the printer: `ams:<unit id>`, or `external` or `external:<key>`.
    pub holder: String,
    /// The AMS unit's id, serial and model; `None` for an external holder.
    pub unit_id: Option<i32>,
    pub unit_serial: Option<String>,
    pub unit_model: Option<String>,
    /// An external holder's name, such as "External left"; `None` for an AMS position.
    pub label: Option<String>,
    /// From 1 within the AMS unit; 1 for an external holder.
    pub position: i32,
    /// What the printer reports in it.
    pub slot: Slot,
    /// A code for what the report cannot settle about it, such as `may_be_on_external_holder`.
    pub note: Option<String>,
}

/// A position that feeds the printer's current job, keyed as `Position` keys it, and the grams the
/// slicer planned to use from it.
#[derive(Debug, Clone, PartialEq)]
pub struct Feed {
    pub holder: String,
    pub position: i32,
    pub grams: f64,
}

/// What a filament unit that can dry, such as an AMS 2 Pro, reports about drying.
#[derive(Debug, Clone, PartialEq)]
pub struct UnitDrying {
    /// Keyed as `Position::holder`: `ams:<unit id>`.
    pub holder: String,
    pub unit_id: Option<i32>,
    pub unit_serial: Option<String>,
    /// As the printer names the unit, such as "AMS 3H".
    pub unit_name: String,
    /// True while it dries, false once it has stopped, and `None` when the report does not say.
    pub active: Option<bool>,
    /// The temperature it is set to dry at, in °C, when it says.
    pub temperature: Option<i32>,
    /// The positions a run dries, from 1, as `Position::position` numbers them.
    pub positions: Vec<i32>,
}

/// An RFID tag a printer read on a spool, named as the filament service stores it: `kind` is
/// the maker's tag kind, such as `bambu_rfid`, and `value` what identifies the spool.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlotTag {
    pub kind: String,
    pub value: String,
}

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
