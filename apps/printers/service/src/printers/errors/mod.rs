//! Printer errors in Prism3D's own terms (#89). Each maker's code maps to one of Prism3D's
//! messages, which has a category, a default level, and text the service owns. The printer's own
//! code is kept beside it, linked to the maker's page for it where there is one.
//!
//! The level says what the print needs: Stop, Act, Check, or Info. The printer's state can raise
//! the most serious job or door error's level, never lower it: a paused job makes it at least Act,
//! and a job the printer ended on an error makes it Stop.
//!
//! Each message also has a place: the part of the card it is about, where it shows (ADR 0012).

mod catalog;
mod detail;

use serde::Deserialize;
use serde::Serialize;
use std::borrow::Cow;

use super::status::PrinterStatus;

pub use catalog::message;
use detail::RecoveryStep;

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

/// The part of the card a message is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Place {
    /// The error panel, while there is a job.
    Job,
    /// A filament slot, named by `slot`.
    Slot,
    /// A filament unit, named by `unit`.
    Unit,
    /// A heater's tile, named by `heater`.
    Heater,
    /// The camera.
    Camera,
    /// The door chip.
    Door,
    /// The notices list: the whole printer.
    Printer,
}

/// An error a printer reports, as Prism3D stores it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Raised {
    /// Prism3D's message id, such as `filament.ran_out`.
    pub message: String,
    /// The printer's own code for it, as its maker writes it, when it gives one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    /// The maker's troubleshooting page or code reference.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    /// An optional title for the link, shown separately from the raw code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link_label: Option<String>,
    /// The printer's own words, for a printer that gives text rather than a code, such as Klipper.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub said: Option<String>,
    /// The slot it is about, such as the one that ran out, when the printer says which.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slot: Option<SlotPlace>,
    /// The filament unit it is about, by its place in the card's list, when the printer says which.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<usize>,
    /// The heater it is about, as Prism3D names heaters: a toolhead's label, `bed`, or `chamber`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heater: Option<String>,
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
            link_label: None,
            said: None,
            slot: None,
            unit: None,
            heater: None,
        }
    }

    pub fn with_code(mut self, code: String, link: Option<String>) -> Self {
        self.code = Some(code);
        self.link = link;
        self
    }

    pub fn with_reference(self, code: String, link: &str, label: &str) -> Self {
        let mut raised = self.with_code(code, Some(link.into()));
        raised.link_label = Some(label.into());
        raised
    }

    pub fn saying(mut self, said: String) -> Self {
        self.said = Some(said);
        self
    }

    pub fn in_slot(mut self, slot: Option<SlotPlace>) -> Self {
        self.slot = slot;
        self
    }

    pub fn in_unit(mut self, unit: Option<usize>) -> Self {
        self.unit = unit;
        self
    }

    pub fn on_heater(mut self, heater: Option<String>) -> Self {
        self.heater = heater;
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
    pub place: Place,
    pub title: &'static str,
    pub detail: Cow<'static, str>,
    /// Ordered actions that also produce the plain-text `detail`.
    #[serde(skip_serializing_if = "<[RecoveryStep]>::is_empty")]
    pub recovery_steps: &'static [RecoveryStep],
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link_label: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub said: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub slot: Option<SlotPlace>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unit: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub heater: Option<String>,
}

/// `raised` with their levels, most serious first. Among errors of one level, one of Prism3D's
/// specific messages comes before a general printer message. `job_state` raises the first that is
/// about the job or the door.
pub fn shown(raised: &[Raised], job_state: Option<&str>) -> Vec<Shown> {
    let order = |error: &Shown| (std::cmp::Reverse(error.level), error.category == "printer");
    let mut shown: Vec<Shown> = raised.iter().map(describe).collect();
    shown.sort_by_key(order);
    if let Some(first) = shown
        .iter_mut()
        .find(|error| matches!(error.place, Place::Job | Place::Door))
    {
        first.level = first.level.max(floor(job_state));
    }
    // The raised one may now outrank a message about another part listed before it.
    shown.sort_by_key(order);
    shown
}

/// Where a message shows. One about a slot, unit, or heater the printer did not name shows on the
/// unit it did name, or else in the printer's notices.
fn place(place: Place, raised: &Raised) -> Place {
    match place {
        Place::Slot if raised.slot.is_some() => Place::Slot,
        Place::Slot | Place::Unit if raised.unit.is_some() || raised.slot.is_some() => Place::Unit,
        Place::Heater if raised.heater.is_some() => Place::Heater,
        Place::Slot | Place::Unit | Place::Heater => Place::Printer,
        other => other,
    }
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
        place: place(message.place, raised),
        title: message.title,
        detail: message.detail.text(),
        recovery_steps: message.detail.steps(),
        code: raised.code.clone(),
        link: raised.link.clone(),
        link_label: raised.link_label.clone(),
        said: raised.said.clone(),
        slot: raised.slot,
        unit: raised.unit.or(raised.slot.map(|slot| slot.unit)),
        heater: raised.heater.clone(),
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
            filament_flowed: false,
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
    fn a_message_shows_on_the_part_the_printer_named_or_else_in_notices() {
        let places = |raised: Raised| shown(&[raised], None)[0].place;
        let slot = Some(SlotPlace { unit: 1, index: 3 });
        let spool = || Raised::new("filament.unknown_spool");
        assert_eq!(places(spool().in_slot(slot)), Place::Slot);
        assert_eq!(places(spool().in_unit(Some(1))), Place::Unit);
        assert_eq!(places(spool()), Place::Printer);
        let unit = || Raised::new("filament.unit_fault");
        assert_eq!(places(unit().in_unit(Some(0))), Place::Unit);
        assert_eq!(places(unit()), Place::Printer);
        let heater = || Raised::new("temperature.heater_fault");
        assert_eq!(
            places(heater().on_heater(Some("bed".into()))),
            Place::Heater
        );
        assert_eq!(places(heater()), Place::Printer);
        assert_eq!(places(Raised::new("monitor.unavailable")), Place::Camera);
        assert_eq!(places(Raised::new(DOOR_OPEN)), Place::Door);
        assert_eq!(places(Raised::new("filament.ran_out")), Place::Job);
        let shown = shown(&[spool().in_slot(slot)], None);
        assert_eq!(shown[0].unit, Some(1));
    }

    #[test]
    fn a_pause_raises_the_most_serious_job_error_not_a_message_about_another_part() {
        let raised = [
            Raised::new("temperature.heater_fault").on_heater(Some("bed".into())),
            Raised::new("maintenance.firmware"),
            Raised::new("plate.first_layer"),
        ];
        let shown = shown(&raised, Some("paused"));
        let level = |id: &str| {
            shown
                .iter()
                .find(|error| error.message == id)
                .unwrap()
                .level
        };
        assert_eq!(level("plate.first_layer"), Level::Act);
        assert_eq!(level("temperature.heater_fault"), Level::Stop);
        assert_eq!(level("maintenance.firmware"), Level::Info);
    }

    #[test]
    fn a_raised_job_message_moves_ahead_of_a_less_serious_one_about_another_part() {
        let raised = [
            Raised::new("filament.unit_fault").in_unit(Some(0)),
            Raised::new("filament.switched"),
        ];
        let ids: Vec<&str> = shown(&raised, Some("paused"))
            .iter()
            .map(|error| error.message)
            .collect();
        assert_eq!(ids, ["filament.switched", "filament.unit_fault"]);
    }

    #[test]
    fn an_unknown_message_id_is_shown_as_a_printer_message() {
        let shown = shown(&[Raised::new("no.such")], None);
        assert_eq!(shown[0].message, "printer.message");
        assert_eq!(shown[0].level, Level::Check);
    }
}
