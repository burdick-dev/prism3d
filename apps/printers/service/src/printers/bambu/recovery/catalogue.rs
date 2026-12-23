//! Reviewed eight-digit Bambu `print_error` actions, not a firmware capability list.
//!
//! Bambu Studio at `e80c5de18619d4a242c687fe2684c53fe4501ed9`:
//! - [Machine data](https://github.com/bambulab/BambuStudio/tree/e80c5de18619d4a242c687fe2684c53fe4501ed9/resources/printers):
//!   `sn_prefix` in `O1S`, `O1D`, `O1E`, `O1C`/`O1C2`, `N7` and `N10`.
//! - [Exact actions and English diagnoses](https://github.com/bambulab/BambuStudio/tree/e80c5de18619d4a242c687fe2684c53fe4501ed9/resources/hms):
//!   `hms_action_<prefix>.json` and `device_error.en` in `hms_en_<prefix>.json`.
//! - [Action handlers](https://github.com/bambulab/BambuStudio/blob/e80c5de18619d4a242c687fe2684c53fe4501ed9/src/slic3r/GUI/DeviceErrorDialog.cpp#L710-L789).
//!
//! A diagnosis without a matching action row does not authorize recovery.

use crate::printers::{models::Model, recovery::Action};

pub(super) fn actions(model: &Model, serial: &str, code: u32) -> &'static [Action] {
    let prefix = match model.id {
        "bambu-h2s" => "093",
        "bambu-h2d" => "094",
        "bambu-h2d-pro" => "239",
        "bambu-h2c" => "31B",
        "bambu-p2s" => "22E",
        "bambu-h3c" => "32X",
        _ => return &[],
    };
    if !serial.starts_with(prefix) {
        return &[];
    }

    match (prefix, code) {
        // 4: refill the same AMS or AMS HT slot before resuming. The H2D
        // diagnosis includes these errors, but 094 has no matching action rows.
        (
            "093" | "22E" | "239" | "31B" | "32X",
            0x0700_8011 | 0x0701_8011 | 0x0702_8011 | 0x0703_8011 | 0x1800_8011 | 0x1801_8011,
        ) => &[Action::RefillResume],
        // Additional AMS HT units and AMS 3H slots on H3C. The 801A manual
        // feed prompts are different and are not part of this refill flow.
        (
            "32X",
            0x1802_8011 | 0x1803_8011 | 0x1804_8011 | 0x1805_8011 | 0x1806_8011 | 0x1807_8011
            | 0x2A00_8011 | 0x2A01_8011 | 0x2A02_8011 | 0x2A03_8011 | 0x2A04_8011 | 0x2A05_8011
            | 0x2A06_8011 | 0x2A07_8011 | 0x2A08_8011,
        ) => &[Action::RefillResume],
        // 7/8: observe extrusion; if retrying, make any filament adjustment
        // before retrying. H3C instead requires pushing while 34 runs.
        ("093" | "094" | "22E" | "239" | "31B", 0x07FF_8007) => {
            &[Action::ExtrudedContinue, Action::RetryFeeding]
        }
        // 9: clear the feed path and check the PTFE connection first.
        // H2D Pro and H2C may also need their AMS-to-extruder setup corrected.
        (
            "093" | "22E" | "239" | "31B" | "32X",
            0x0700_8006 | 0x0701_8006 | 0x1800_8006 | 0x1801_8006,
        )
        | ("22E" | "31B" | "32X", 0x0702_8006 | 0x0703_8006)
        | (
            "32X",
            0x1802_8006 | 0x1803_8006 | 0x1804_8006 | 0x1805_8006 | 0x1806_8006 | 0x1807_8006,
        ) => &[Action::ContinueFeeding],
        // AMS 3H: after fixing the feed path, withdraw filament from the
        // PrintTool before continuing.
        (
            "32X",
            0x2A00_8006 | 0x2A01_8006 | 0x2A02_8006 | 0x2A03_8006 | 0x2A04_8006 | 0x2A05_8006
            | 0x2A06_8006 | 0x2A07_8006 | 0x2A08_8006,
        ) => &[Action::ContinueFeeding],
        // 34: for this H3C unload fault, resolve the broken or stuck filament
        // or stuck spool before retrying; no handling during the retry.
        ("32X", 0x0700_801D) => &[Action::RetryFixed],
        // 28 only (not 27): check plate seating and marker visibility first.
        // The 094 diagnosis is instead an unknown plate type.
        ("093" | "22E" | "239" | "31B" | "32X", 0x0500_8062) => &[Action::FixedResume],
        _ => &[],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::printers::models::find;

    fn offered(id: &str, serial: &str, code: u32) -> &'static [Action] {
        actions(find(id).expect("configured model fixture"), serial, code)
    }

    #[test]
    fn matches_both_the_configured_model_and_the_serial_prefix() {
        for (id, serial) in [
            ("bambu-h2s", "22E-TEST"),
            ("bambu-p2s", "093-TEST"),
            ("bambu-h3c", "32x-TEST"),
            ("bambu-h2s", "09"),
            ("bambu-h2s", "🙂093-TEST"),
            ("bambu-a1", "093-TEST"),
            ("bambu-a1", "039-TEST"),
        ] {
            assert!(offered(id, serial, 0x0700_8011).is_empty(), "{id} {serial}");
        }
    }

    #[test]
    fn refills_standard_ams_and_verified_ht_and_3h_slots() {
        for (id, serial, code) in [
            ("bambu-h2s", "093-TEST", 0x0700_8011),
            ("bambu-p2s", "22E-TEST", 0x0701_8011),
            ("bambu-h2d-pro", "239-TEST", 0x0702_8011),
            ("bambu-h2c", "31B-TEST", 0x0703_8011),
            ("bambu-h2s", "093-TEST", 0x1800_8011),
            ("bambu-p2s", "22E-TEST", 0x1801_8011),
            ("bambu-h3c", "32X-TEST", 0x1807_8011),
            ("bambu-h3c", "32X-TEST", 0x2A00_8011),
            ("bambu-h3c", "32X-TEST", 0x2A08_8011),
        ] {
            assert_eq!(offered(id, serial, code), &[Action::RefillResume]);
        }
    }

    #[test]
    fn offers_both_extrusion_choices_only_for_the_reviewed_prompt() {
        for (id, serial) in [
            ("bambu-h2s", "093-TEST"),
            ("bambu-h2d", "094-TEST"),
            ("bambu-h2d-pro", "239-TEST"),
            ("bambu-h2c", "31B-TEST"),
            ("bambu-p2s", "22E-TEST"),
        ] {
            assert_eq!(
                offered(id, serial, 0x07FF_8007),
                &[Action::ExtrudedContinue, Action::RetryFeeding]
            );
        }
        assert!(offered("bambu-h3c", "32X-TEST", 0x07FF_8007).is_empty());
    }

    #[test]
    fn continues_or_retries_the_reviewed_ams_step() {
        for (id, serial, code) in [
            ("bambu-h2s", "093-TEST", 0x0700_8006),
            ("bambu-p2s", "22E-TEST", 0x0700_8006),
            ("bambu-h2d-pro", "239-TEST", 0x1801_8006),
            ("bambu-h2c", "31B-TEST", 0x0703_8006),
            ("bambu-h3c", "32X-TEST", 0x1807_8006),
            ("bambu-h3c", "32X-TEST", 0x2A08_8006),
        ] {
            assert_eq!(offered(id, serial, code), &[Action::ContinueFeeding]);
        }
        assert_eq!(
            offered("bambu-h3c", "32X-TEST", 0x0700_801D),
            &[Action::RetryFixed]
        );
    }

    #[test]
    fn offers_only_the_checked_plate_fix() {
        assert_eq!(
            offered("bambu-p2s", "22E-TEST", 0x0500_8062),
            &[Action::FixedResume]
        );
        assert!(offered("bambu-h2d", "094-TEST", 0x0500_8062).is_empty());
    }

    #[test]
    fn unreviewed_faults_stay_at_the_printer() {
        for (id, serial, code) in [
            ("bambu-h2d", "094-TEST", 0x0700_8011),
            ("bambu-h2d", "094-TEST", 0x0700_8006),
            ("bambu-h2s", "093-TEST", 0x0702_8006),
            ("bambu-p2s", "22E-TEST", 0x1802_8011),
            ("bambu-h2s", "093-TEST", 0x07FF_8011),
            ("bambu-p2s", "22E-TEST", 0x07FF_8006),
            ("bambu-h3c", "32X-TEST", 0x07FF_8011),
            ("bambu-h3c", "32X-TEST", 0x2A00_801A),
            ("bambu-h3c", "32X-TEST", 0x2A00_800F),
            ("bambu-h3c", "32X-TEST", 0x2A00_804B),
            ("bambu-p2s", "22E-TEST", 0x0500_4070),
            ("bambu-p2s", "22E-TEST", 0x0000_8011),
        ] {
            assert!(offered(id, serial, code).is_empty(), "{id} {code:08X}");
        }
    }
}
