//! Job faults in Snapmaker's Moonraker dialect. Stock Klipper doesn't send this object.
//! `print_stats.exception` holds the four decimal parts of the touchscreen code:
//! https://github.com/Snapmaker/u1-klipper/blob/ec74215dee209a47fcde0f5db42894fd1d4f2532/klippy/extras/print_stats.py#L80-L92

use serde_json::Value;

use crate::printers::errors::Raised;

const REFERENCE: &str = "https://wiki.snapmaker.com/en/snapmaker_u1/troubleshooting/u1_error_codes";
// The guides list the exact pickup codes they cover. Toolhead 1's generic code is in the table.
const PICKING_GUIDES: [&str; 4] = [
    REFERENCE,
    "https://wiki.snapmaker.com/en/snapmaker_u1/troubleshooting/u1_toolhead_2_picking_failure",
    "https://wiki.snapmaker.com/en/snapmaker_u1/troubleshooting/u1_toolhead_3_picking_failure",
    "https://wiki.snapmaker.com/en/snapmaker_u1/troubleshooting/u1_toolhead_4_picking_failure",
];

struct Code {
    level: u16,
    module: u16,
    index: u16,
    fault: u16,
}

impl Code {
    fn read(exception: &Value) -> Option<Self> {
        let level = part(exception, "level")?;
        let module = part(exception, "id")?;
        // The status of the job determines Prism3D's level. These vendor levels only
        // distinguish a real job fault from an empty or informational exception.
        if !matches!(level, 2 | 3) || module == 0 {
            return None;
        }
        Some(Self {
            level,
            module,
            index: part(exception, "index")?,
            fault: part(exception, "code")?,
        })
    }

    fn displayed(&self) -> String {
        format!(
            "{:04}-{:04}-{:04}-{:04}",
            self.level, self.module, self.index, self.fault
        )
    }

    fn documented(&self) -> Option<(&'static str, &'static str)> {
        Some(match (self.level, self.module, self.index, self.fault) {
            (2, 523, 0, 21) | (2, 523, 1..=3, 21..=35) => (
                "hardware.toolhead_pickup_failed",
                PICKING_GUIDES[usize::from(self.index)],
            ),
            (2, 523, 0..=3, 19) => ("hardware.toolhead_parking_failed", REFERENCE),
            (2, 528, 0, 0) => (
                "motion.homing_failed",
                "https://wiki.snapmaker.com/en/snapmaker_u1/troubleshooting/U1_homing_failure",
            ),
            (3, 528 | 530, 0, 27) => (
                "motion.homing_failed",
                "https://wiki.snapmaker.com/en/snapmaker_u1/troubleshooting/corexy_home_is_unstable",
            ),
            _ => return None,
        })
    }
}

fn part(exception: &Value, name: &str) -> Option<u16> {
    u16::try_from(exception.get(name)?.as_u64()?)
        .ok()
        .filter(|part| *part <= 9999)
}

/// Do not raise an old exception during printing, after cancellation, or outside a job.
pub(super) fn job_fault(state: Option<&str>, exception: Option<&Value>) -> Option<Raised> {
    let fallback = match state {
        Some("paused") => "printer.needs_person",
        Some("error") => "printer.failed",
        _ => return None,
    };
    let code = Code::read(exception?)?;
    let (message, link) = code
        .documented()
        .map_or((fallback, None), |(message, link)| {
            (message, Some(link.into()))
        });
    Some(Raised::new(message).with_code(code.displayed(), link))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_four_decimal_parts_find_the_matching_u1_guide() {
        for (state, fields, code, message, guide) in [
            (
                "paused",
                [2, 523, 2, 35],
                "0002-0523-0002-0035",
                "hardware.toolhead_pickup_failed",
                "u1_toolhead_3_picking_failure",
            ),
            (
                "paused",
                [2, 523, 0, 19],
                "0002-0523-0000-0019",
                "hardware.toolhead_parking_failed",
                "u1_error_codes",
            ),
            (
                "paused",
                [2, 528, 0, 0],
                "0002-0528-0000-0000",
                "motion.homing_failed",
                "U1_homing_failure",
            ),
            (
                "error",
                [3, 530, 0, 27],
                "0003-0530-0000-0027",
                "motion.homing_failed",
                "corexy_home_is_unstable",
            ),
        ] {
            let [level, id, index, fault] = fields;
            let raw = json!({"level": level, "id": id, "index": index, "code": fault});
            let shown = job_fault(Some(state), Some(&raw)).unwrap();
            assert_eq!(shown.code.as_deref(), Some(code));
            assert_eq!(shown.message, message);
            assert_eq!(
                shown.link.unwrap(),
                format!("https://wiki.snapmaker.com/en/snapmaker_u1/troubleshooting/{guide}")
            );
        }
    }

    #[test]
    fn a_valid_but_undocumented_u1_code_does_not_get_a_guessed_explanation_or_link() {
        let unknown = json!({"level": 2, "id": 523, "index": 0, "code": 35});
        let shown = job_fault(Some("paused"), Some(&unknown)).unwrap();
        assert_eq!(shown.message, "printer.needs_person");
        assert_eq!(shown.code.as_deref(), Some("0002-0523-0000-0035"));
        assert_eq!(shown.link, None);
    }

    #[test]
    fn stale_informational_and_malformed_exceptions_are_not_job_faults() {
        let valid = json!({"level": 2, "id": 523, "index": 1, "code": 21});
        for state in [None, Some("printing"), Some("cancelled"), Some("complete")] {
            assert!(job_fault(state, Some(&valid)).is_none());
        }
        for invalid in [
            json!({}),
            json!({"level": 1, "id": 523, "index": 1, "code": 21}),
            json!({"level": 2, "id": 0, "index": 1, "code": 21}),
            json!({"level": 2, "id": 523, "index": 1, "code": 10000}),
            json!({"level": 2, "id": 523, "index": "1", "code": 21}),
        ] {
            assert!(job_fault(Some("paused"), Some(&invalid)).is_none());
        }
    }
}
