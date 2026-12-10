//! Prism3D's messages: one list for every maker, in Prism3D's own words. Localisation (#109)
//! will look a message's text up by its id.

use super::Level;

#[derive(Debug, PartialEq, Eq)]
pub struct Message {
    pub id: &'static str,
    /// Filament, extrusion, plate, temperature, motion, enclosure, monitor, hardware,
    /// maintenance, or printer.
    pub category: &'static str,
    pub level: Level,
    pub title: &'static str,
    pub detail: &'static str,
}

const fn m(
    id: &'static str,
    category: &'static str,
    level: Level,
    title: &'static str,
    detail: &'static str,
) -> Message {
    Message {
        id,
        category,
        level,
        title,
        detail,
    }
}

const MESSAGES: &[Message] = &[
    m(
        "filament.ran_out",
        "filament",
        Level::Act,
        "Filament ran out",
        "Load the same filament, then resume.",
    ),
    m(
        "filament.tangled",
        "filament",
        Level::Act,
        "Filament may be tangled",
        "Check the spool and the path to the printer, free the filament, then resume.",
    ),
    m(
        "filament.not_feeding",
        "filament",
        Level::Act,
        "Filament didn't feed",
        "Check the filament's end and its path into the toolhead, then resume.",
    ),
    m(
        "filament.broken",
        "filament",
        Level::Act,
        "Filament may have broken",
        "Clear the broken piece from the path and reload the filament, then resume.",
    ),
    m(
        "filament.switched",
        "filament",
        Level::Info,
        "Switched to a matching spool",
        "A spool ran out and the printer carried on from another with the same filament.",
    ),
    m(
        "filament.unknown_spool",
        "filament",
        Level::Info,
        "Couldn't read the spool",
        "The printer couldn't identify a spool. Set its filament by hand if it matters.",
    ),
    m(
        "filament.unit_fault",
        "filament",
        Level::Check,
        "Filament unit problem",
        "The filament unit reported a problem. The printer's code says which part.",
    ),
    m(
        "extrusion.clogged",
        "extrusion",
        Level::Stop,
        "Nozzle may be clogged",
        "The extruder couldn't push filament. Clear the nozzle before the next print.",
    ),
    m(
        "extrusion.poor",
        "extrusion",
        Level::Check,
        "Extrusion may be poor",
        "The printer saw signs it isn't extruding normally. Check the print.",
    ),
    m(
        "plate.foreign_object",
        "plate",
        Level::Act,
        "Something is on the plate",
        "Clear the plate, then resume.",
    ),
    m(
        "plate.not_detected",
        "plate",
        Level::Act,
        "Plate isn't placed right",
        "Check the plate is on the bed and aligned, then resume.",
    ),
    m(
        "plate.first_layer",
        "plate",
        Level::Check,
        "First layer may be poor",
        "Check the first layer and decide whether to stop the print.",
    ),
    m(
        "temperature.chamber_hot",
        "temperature",
        Level::Act,
        "Chamber is too hot",
        "Let heat out: open the door or switch the air duct to exhaust, then resume.",
    ),
    m(
        "temperature.cooling",
        "temperature",
        Level::Act,
        "Too hot to start",
        "Let the printer cool to room temperature, then start the print again.",
    ),
    m(
        "temperature.heater_fault",
        "temperature",
        Level::Stop,
        "Heater fault",
        "A heater or its sensor isn't working. Check it before printing again.",
    ),
    m(
        "monitor.spaghetti",
        "monitor",
        Level::Check,
        "Print may have failed",
        "The camera saw what looks like spaghetti. Check the print and decide whether to stop.",
    ),
    m(
        "monitor.unavailable",
        "monitor",
        Level::Info,
        "Print monitoring is off",
        "A camera or sensor isn't working, so the printer can't watch this print.",
    ),
    m(
        "hardware.fault",
        "hardware",
        Level::Check,
        "Hardware problem",
        "Part of the printer reported a fault. The printer's code says which part.",
    ),
    m(
        "maintenance.firmware",
        "maintenance",
        Level::Info,
        "Firmware update needed",
        "Part of the printer needs a firmware update to match the rest.",
    ),
    m(
        "printer.failed",
        "printer",
        Level::Stop,
        "Print failed",
        "The printer ended the job with an error.",
    ),
    m(
        "printer.needs_person",
        "printer",
        Level::Act,
        "Printer needs a person",
        "The printer has paused and is waiting for someone at the printer.",
    ),
    m(
        "enclosure.door_open",
        "enclosure",
        Level::Check,
        "Door is open",
        "Close the door.",
    ),
    m(
        "printer.message",
        "printer",
        Level::Check,
        "Printer message",
        "The printer raised something Prism3D doesn't describe yet. The printer's code says what.",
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

    #[test]
    fn every_message_has_a_unique_id_in_its_own_category() {
        for (index, message) in MESSAGES.iter().enumerate() {
            assert!(
                message.id.starts_with(&format!("{}.", message.category)),
                "{}",
                message.id
            );
            assert!(
                MESSAGES[..index].iter().all(|other| other.id != message.id),
                "{} is listed twice",
                message.id
            );
        }
    }
}
