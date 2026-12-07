//! What a printer reports, in terms that do not depend on its protocol.

use serde::Deserialize;
use serde::Serialize;

#[derive(Debug, Clone, PartialEq)]
pub struct PrinterStatus {
    pub state: String,
    pub job_state: Option<String>,
    pub job_name: Option<String>,
    pub job_progress: Option<f64>,
    /// Seconds the current job has spent printing, as Klipper reports it.
    pub print_duration: Option<f64>,
    /// The printer's own estimate of the seconds left in the job, when it gives one.
    pub remaining_seconds: Option<f64>,
    /// `None` means this poll did not read the heaters, so the stored values stay.
    pub readings: Option<Readings>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Readings {
    /// The active toolhead, or the only one.
    pub nozzle: Option<f64>,
    pub bed: Option<f64>,
    pub chamber: Option<f64>,
    pub toolheads: Vec<Toolhead>,
    /// `None` when the printer does not report what is loaded.
    pub slots: Option<Vec<Slot>>,
    /// Whether the chamber light is on. `None` when the printer has no light it reports.
    pub light: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Toolhead {
    pub label: String,
    pub temperature: Option<f64>,
    pub target: Option<f64>,
    pub active: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Slot {
    pub index: usize,
    pub loaded: bool,
    pub material: Option<String>,
    pub color: Option<String>,
}
