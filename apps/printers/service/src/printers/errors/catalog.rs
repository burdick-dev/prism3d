//! Prism3D's messages: one list for every maker, in Prism3D's own words. Localisation (#109)
//! will look a message's text up by its id.

use super::Level;
use super::Place;
use super::detail::{Detail, RecoveryStep};

#[derive(Debug, PartialEq, Eq)]
pub struct Message {
    pub id: &'static str,
    /// Filament, extrusion, plate, temperature, motion, enclosure, monitor, hardware,
    /// maintenance, or printer.
    pub category: &'static str,
    pub level: Level,
    /// The part of the card it is about, where it shows.
    pub place: Place,
    pub title: &'static str,
    pub(super) detail: Detail,
}

const fn m(
    id: &'static str,
    category: &'static str,
    level: Level,
    place: Place,
    title: &'static str,
    detail: &'static str,
) -> Message {
    Message {
        id,
        category,
        level,
        place,
        title,
        detail: Detail::Explanation(detail),
    }
}

const MESSAGES: &[Message] = &[
    m(
        "filament.ran_out",
        "filament",
        Level::Act,
        Place::Job,
        "Filament ran out",
        "Load the same filament, then resume.",
    ),
    m(
        "filament.tangled",
        "filament",
        Level::Act,
        Place::Job,
        "Filament may be tangled",
        "Check the spool and the path to the printer, free the filament, then resume.",
    ),
    m(
        "filament.not_feeding",
        "filament",
        Level::Act,
        Place::Job,
        "Filament didn't feed",
        "Check the filament's end and its path into the toolhead, then resume.",
    ),
    m(
        "filament.ams_not_feeding",
        "filament",
        Level::Act,
        Place::Job,
        "AMS couldn't feed filament",
        "Check for tangled filament, a stuck spool, or a loose feed tube. On printers with more than one nozzle, check the AMS is set up for the right extruder.",
    ),
    m(
        "filament.not_feeding_3h",
        "filament",
        Level::Act,
        Place::Job,
        "AMS 3H couldn't feed filament",
        "Check for tangles, a stuck spool, or a loose feed tube. After fixing the feed path, withdraw the filament from the print tool before continuing.",
    ),
    m(
        "filament.not_unloading",
        "filament",
        Level::Act,
        Place::Job,
        "Filament couldn't unload",
        "Check for broken or stuck filament in the print tool, or a stuck spool. Fix it before retrying.",
    ),
    m(
        "filament.broken",
        "filament",
        Level::Act,
        Place::Job,
        "Filament may have broken",
        "Clear the broken piece from the path and reload the filament, then resume.",
    ),
    m(
        "filament.switched",
        "filament",
        Level::Info,
        Place::Job,
        "Switched to a matching spool",
        "A spool ran out and the printer carried on from another with the same filament.",
    ),
    m(
        "filament.unknown_spool",
        "filament",
        Level::Info,
        Place::Slot,
        "Couldn't read the spool",
        "The printer couldn't identify a spool. Set its filament by hand if it matters.",
    ),
    m(
        "filament.unit_fault",
        "filament",
        Level::Check,
        Place::Unit,
        "Filament unit problem",
        "The filament unit reported a problem. The printer's code says which part.",
    ),
    m(
        "extrusion.clogged",
        "extrusion",
        Level::Stop,
        Place::Job,
        "Nozzle may be clogged",
        "The extruder couldn't push filament. Clear the nozzle before the next print.",
    ),
    m(
        "extrusion.poor",
        "extrusion",
        Level::Check,
        Place::Job,
        "Extrusion may be poor",
        "The printer saw signs it isn't extruding normally. Check the print.",
    ),
    m(
        "extrusion.check_flow",
        "extrusion",
        Level::Act,
        Place::Job,
        "Check whether filament came out",
        "Look at the nozzle named on the printer screen. Follow the printer's instructions if no filament came out.",
    ),
    m(
        "plate.foreign_object",
        "plate",
        Level::Act,
        Place::Job,
        "Something is on the plate",
        "Clear the plate, then resume.",
    ),
    m(
        "plate.not_detected",
        "plate",
        Level::Act,
        Place::Job,
        "Plate isn't placed right",
        "Check the plate is on the bed and aligned, then resume.",
    ),
    m(
        "plate.marker_not_found",
        "plate",
        Level::Act,
        Place::Job,
        "Build plate marker not found",
        "Check that the plate is seated correctly and its alignment marker is visible before trying again.",
    ),
    m(
        "plate.check_setup",
        "plate",
        Level::Act,
        Place::Job,
        "Check the build plate",
        "Make sure the correct plate is selected, seated and aligned, and its marker is visible.",
    ),
    m(
        "plate.first_layer",
        "plate",
        Level::Check,
        Place::Job,
        "First layer may be poor",
        "Check the first layer and decide whether to stop the print.",
    ),
    m(
        "temperature.chamber_hot",
        "temperature",
        Level::Act,
        Place::Job,
        "Chamber is too hot",
        "Let heat out: open the door or switch the air duct to exhaust, then resume.",
    ),
    m(
        "temperature.cooling",
        "temperature",
        Level::Act,
        Place::Job,
        "Too hot to start",
        "Let the printer cool to room temperature, then start the print again.",
    ),
    m(
        "temperature.heater_fault",
        "temperature",
        Level::Stop,
        Place::Heater,
        "Heater fault",
        "A heater or its sensor isn't working. Check it before printing again.",
    ),
    m(
        "monitor.spaghetti",
        "monitor",
        Level::Check,
        Place::Job,
        "Print may have failed",
        "The camera saw what looks like spaghetti. Check the print and decide whether to stop.",
    ),
    m(
        "monitor.unavailable",
        "monitor",
        Level::Info,
        Place::Camera,
        "Print monitoring is off",
        "A camera or sensor isn't working, so the printer can't watch this print.",
    ),
    m(
        "hardware.fault",
        "hardware",
        Level::Check,
        Place::Printer,
        "Hardware problem",
        "Part of the printer reported a fault. The printer's code says which part.",
    ),
    Message {
        id: "hardware.sd_write_protected",
        category: "hardware",
        level: Level::Act,
        place: Place::Job,
        title: "SD card is write-protected",
        detail: Detail::Recovery(&[
            RecoveryStep::CheckCardOnComputer,
            RecoveryStep::ReplaceIfReadOnly,
        ]),
    },
    m(
        "maintenance.firmware",
        "maintenance",
        Level::Info,
        Place::Printer,
        "Firmware update needed",
        "Part of the printer needs a firmware update to match the rest.",
    ),
    m(
        "printer.failed",
        "printer",
        Level::Stop,
        Place::Job,
        "Print failed",
        "The printer ended the job with an error.",
    ),
    m(
        "printer.needs_person",
        "printer",
        Level::Act,
        Place::Job,
        "Printer needs a person",
        "The printer has paused and is waiting for someone at the printer.",
    ),
    m(
        "enclosure.door_open",
        "enclosure",
        Level::Check,
        Place::Door,
        "Door is open",
        "Close the door.",
    ),
    m(
        "printer.message",
        "printer",
        Level::Check,
        Place::Printer,
        "Printer message",
        "The printer raised something Prism3D doesn't describe yet. The printer's code says what.",
    ),
    m(
        "hardware.toolhead_pickup_failed",
        "hardware",
        Level::Act,
        Place::Job,
        "Toolhead couldn’t attach",
        "Check that the toolhead is seated squarely in its dock and that nothing is blocking it before retrying.",
    ),
    m(
        "hardware.toolhead_parking_failed",
        "hardware",
        Level::Act,
        Place::Job,
        "Toolhead couldn’t park",
        "Check that the destination dock is clear and unobstructed before retrying.",
    ),
    m(
        "motion.homing_failed",
        "motion",
        Level::Act,
        Place::Job,
        "Homing failed",
        "Check for anything blocking the printer’s movement. Follow the homing guide before trying again.",
    ),
];

/// The message with this id, or the general printer message for one Prism3D does not know.
pub fn message(id: &str) -> &'static Message {
    MESSAGES
        .iter()
        .find(|message| message.id == id)
        .or_else(|| {
            MESSAGES
                .iter()
                .find(|message| message.id == "printer.message")
        })
        .expect("the printer message is listed")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::printers::errors::{Raised, SlotPlace, shown};
    use std::borrow::Cow;

    #[test]
    fn every_known_error_reaches_the_card_with_its_catalog_guidance() {
        for expected in MESSAGES {
            let raised = Raised::new(expected.id);
            let located = match expected.place {
                Place::Slot => raised.in_slot(Some(SlotPlace { unit: 0, index: 1 })),
                Place::Unit => raised.in_unit(Some(0)),
                Place::Heater => raised.on_heater(Some("bed".into())),
                _ => raised,
            };
            let card = shown(&[located], None);
            assert_eq!(card.len(), 1, "{}", expected.id);
            let error = &card[0];
            assert_eq!(error.recovery_steps, expected.detail.steps());
            if let Cow::Borrowed(text) = &error.detail {
                let displayed = m(
                    error.message,
                    error.category,
                    error.level,
                    error.place,
                    error.title,
                    text,
                );
                assert_eq!(&displayed, expected);
            } else {
                assert_eq!(error.detail, expected.detail.text());
            }
        }
    }

    #[test]
    fn every_message_has_a_unique_id_in_its_own_category() {
        for (index, message) in MESSAGES.iter().enumerate() {
            let (category, name) = message.id.split_once('.').expect(message.id);
            assert_eq!(category, message.category, "{}", message.id);
            assert!(!name.is_empty(), "{}", message.id);
            assert!(
                MESSAGES[..index].iter().all(|other| other.id != message.id),
                "{} is listed twice",
                message.id
            );
        }
    }
}
