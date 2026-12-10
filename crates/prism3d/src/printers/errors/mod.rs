//! Printer errors in Prism3D's own terms (#89). Each maker's code maps to one of Prism3D's
//! messages, which has a category, a default level, and text the service owns. The printer's own
//! code is kept beside it, linked to the maker's page for it where there is one.
//!
//! The level says what the print needs: Stop, Act, Check, or Info. The printer's state can raise
//! the most serious error's level, never lower it: a paused job makes it at least Act, and a job
//! the printer ended on an error makes it Stop.

mod catalogue;

use serde::Deserialize;
use serde::Serialize;

use super::status::PrinterStatus;

pub use catalogue::message;

/// What the print needs, from least to most.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    /// Nothing is wrong.
    Info,
    /// The print carries on, but something may be wrong.
    Check,
    /// The print waits until a person acts.
    Act,
    /// The print has to stop now, or the printer has stopped it.
    Stop,
}

impl Level {
    pub fn as_str(self) -> &'static str {
        match self {
            Level::Info => "info",
            Level::Check => "check",
            Level::Act => "act",
            Level::Stop => "stop",
        }
    }
}

/// An error a printer reports, as Prism3D stores it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Raised {
    /// Prism3D's message id, such as `filament.ran_out`.
    pub message: String,
    /// The printer's own code for it, as its maker writes it, when it gives one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    /// The maker's page for the code, when there is one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    /// The printer's own words, for a printer that gives text rather than a code, such as Klipper.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub said: Option<String>,
    /// The slot it is about, such as the one that ran out, when the printer says which.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slot: Option<SlotPlace>,
}

/// A slot as the card's filament list names it: its unit by place, and its number from 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlotPlace {
    pub unit: usize,
    pub index: usize,
}

impl Raised {
    pub fn new(message: &str) -> Self {
        Self {
            message: message.to_string(),
            code: None,
            link: None,
            said: None,
            slot: None,
        }
    }

    pub fn with_code(mut self, code: String, link: Option<String>) -> Self {
        self.code = Some(code);
        self.link = link;
        self
    }

    pub fn saying(mut self, said: String) -> Self {
        self.said = Some(said);
        self
    }

    pub fn in_slot(mut self, slot: Option<SlotPlace>) -> Self {
        self.slot = slot;
        self
    }
}

/// The message for a door open during a job.
pub const DOOR_OPEN: &str = "enclosure.door_open";

/// `status` with the door raised as an error while a job is printing or paused with it open, on
/// a printer whose door sensor means something.
pub fn with_door(mut status: PrinterStatus, door_sensor: bool) -> PrinterStatus {
    let open = status
        .readings
        .as_ref()
        .and_then(|readings| readings.details.door_open)
        == Some(true);
    let running = matches!(status.job_state.as_deref(), Some("printing" | "paused"));
    if door_sensor && open && running {
        status.errors.push(Raised::new(DOOR_OPEN));
    }
    status
}

/// An error with its message described and its level settled, most serious first.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Shown {
    pub message: &'static str,
    pub category: &'static str,
    pub level: Level,
    pub title: &'static str,
    pub detail: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub said: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub slot: Option<SlotPlace>,
}

/// `raised` with their levels, most serious first. Among errors of one level, one of Prism3D's
/// specific messages comes before a general printer message. `job_state` raises the first.
pub fn shown(raised: &[Raised], job_state: Option<&str>) -> Vec<Shown> {
    let mut shown: Vec<Shown> = raised.iter().map(describe).collect();
    shown.sort_by_key(|error| (std::cmp::Reverse(error.level), error.category == "printer"));
    if let Some(first) = shown.first_mut() {
        first.level = first.level.max(floor(job_state));
    }
    shown
}

/// The least level a job in `job_state` gives its most serious error.
fn floor(job_state: Option<&str>) -> Level {
    match job_state {
        Some("paused") => Level::Act,
        Some("error") => Level::Stop,
        _ => Level::Info,
    }
}

fn describe(raised: &Raised) -> Shown {
    let message = message(&raised.message);
    Shown {
        message: message.id,
        category: message.category,
        level: message.level,
        title: message.title,
        detail: message.detail,
        code: raised.code.clone(),
        link: raised.link.clone(),
        said: raised.said.clone(),
        slot: raised.slot,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pause_raises_the_most_serious_error_to_act_and_leaves_the_rest() {
        let raised = [
            Raised::new("filament.unknown_spool"),
            Raised::new("monitor.spaghetti"),
        ];
        let shown = shown(&raised, Some("paused"));
        assert_eq!(shown[0].message, "monitor.spaghetti");
        assert_eq!(shown[0].level, Level::Act);
        assert_eq!(shown[1].level, Level::Info);
    }

    #[test]
    fn a_failed_job_makes_its_error_stop_and_nothing_lowers_a_level() {
        let failed = shown(&[Raised::new("filament.tangled")], Some("error"));
        assert_eq!(failed[0].level, Level::Stop);
        let printing = shown(&[Raised::new("extrusion.clogged")], Some("printing"));
        assert_eq!(printing[0].level, Level::Stop);
    }

    #[test]
    fn a_specific_message_comes_before_a_general_one_of_the_same_level() {
        let raised = [
            Raised::new("printer.failed").with_code("0300-8016".into(), None),
            Raised::new("extrusion.clogged"),
        ];
        assert_eq!(
            shown(&raised, Some("error"))[0].message,
            "extrusion.clogged"
        );
    }

    fn door(job_state: &str, open: Option<bool>, door_sensor: bool) -> Vec<String> {
        let mut readings = crate::printers::status::Readings::default();
        readings.details.door_open = open;
        let status = PrinterStatus {
            state: "connected".into(),
            job_state: Some(job_state.into()),
            job_name: None,
            job_id: None,
            job_progress: None,
            print_duration: None,
            remaining_seconds: None,
            readings: Some(readings),
            errors: Vec::new(),
        };
        let status = with_door(status, door_sensor);
        status
            .errors
            .into_iter()
            .map(|error| error.message)
            .collect()
    }

    #[test]
    fn an_open_door_is_raised_only_during_a_job_on_a_printer_with_a_door_sensor() {
        assert_eq!(door("printing", Some(true), true), [DOOR_OPEN]);
        assert_eq!(door("paused", Some(true), true), [DOOR_OPEN]);
        assert!(door("standby", Some(true), true).is_empty());
        assert!(door("printing", Some(false), true).is_empty());
        assert!(door("printing", None, true).is_empty());
        assert!(door("printing", Some(true), false).is_empty());
    }

    #[test]
    fn an_unknown_message_id_is_shown_as_a_printer_message() {
        let shown = shown(&[Raised::new("no.such")], None);
        assert_eq!(shown[0].message, "printer.message");
        assert_eq!(shown[0].level, Level::Check);
    }
}
