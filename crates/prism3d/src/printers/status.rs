//! What a printer reports, in terms that do not depend on its protocol.

use serde::Deserialize;
use serde::Serialize;

pub(super) use printer_service::material_readings::{Filament, NozzleInfo, Slot, SlotTag};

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
