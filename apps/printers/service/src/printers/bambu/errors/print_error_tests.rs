use super::errors;
use serde_json::json;

#[test]
fn a_print_error_keeps_the_code_and_labels_the_general_reference() {
    let raised = errors(&json!({"gcode_state": "PAUSE", "print_error": 0x0703_8011}));
    assert_eq!(raised[0].message, "filament.ran_out");
    assert_eq!(raised[0].code.as_deref(), Some("0703-8011"));
    assert_eq!(
        raised[0].link.as_deref(),
        Some("https://wiki.bambulab.com/en/hms/error-code")
    );
    assert_eq!(
        raised[0].link_label.as_deref(),
        Some("Bambu error-code reference")
    );
}

#[test]
fn a_documented_nozzle_clog_links_to_the_troubleshooting_guide() {
    let raised = errors(&json!({"gcode_state": "FAILED", "print_error": "03008016"}));
    assert_eq!(raised[0].message, "extrusion.clogged");
    assert_eq!(raised[0].code.as_deref(), Some("0300-8016"));
    assert_eq!(
        raised[0].link.as_deref(),
        Some("https://wiki.bambulab.com/en/filament-acc/filament/print-quality/clog")
    );
    assert_eq!(
        raised[0].link_label.as_deref(),
        Some("Bambu nozzle clog guide")
    );
    let ams = errors(&json!({"gcode_state": "PAUSE", "print_error": "07008016"}));
    assert_eq!(ams[0].message, "extrusion.poor");
    assert_eq!(
        ams[0].link_label.as_deref(),
        Some("Bambu error-code reference")
    );
}

#[test]
fn documented_card_and_plate_marker_errors_get_distinct_messages() {
    for (code, expected) in [
        (0x0500_4016, "hardware.sd_write_protected"),
        (0x0501_4016, "printer.needs_person"),
        (0x0C00_8009, "plate.marker_not_found"),
        (0x0300_8019, "plate.not_detected"),
    ] {
        let raised = errors(&json!({"gcode_state": "PAUSE", "print_error": code}));
        assert_eq!(raised[0].message, expected);
    }
}

#[test]
fn reviewed_recovery_faults_have_guidance_even_without_an_offer() {
    for (code, expected) in [
        (0x0500_8062, "plate.check_setup"),
        (0x07FF_8007, "extrusion.check_flow"),
        (0x0700_801D, "filament.not_unloading"),
        (0x0703_8006, "filament.ams_not_feeding"),
        (0x1807_8006, "filament.ams_not_feeding"),
        (0x2A01_8006, "filament.not_feeding_3h"),
        (0x2A08_8011, "filament.ran_out"),
        (0x2A09_8011, "printer.needs_person"),
        (0x2A01_8012, "printer.needs_person"),
    ] {
        let raised = errors(&json!({"gcode_state": "PAUSE", "print_error": code}));
        assert_eq!(raised[0].message, expected);
    }
}

#[test]
fn an_unlisted_print_error_follows_what_the_printer_did() {
    let failed = errors(&json!({"gcode_state": "FAILED", "print_error": 0x0300_9999}));
    assert_eq!(failed[0].message, "printer.failed");
    let paused = errors(&json!({"gcode_state": "PAUSE", "print_error": 0x0300_9999}));
    assert_eq!(paused[0].message, "printer.needs_person");
    assert_eq!(paused[0].code.as_deref(), Some("0300-9999"));
    assert_eq!(
        paused[0].link_label.as_deref(),
        Some("Bambu error-code reference")
    );
}

#[test]
fn a_print_error_left_from_an_earlier_job_is_not_raised_while_printing() {
    let running = json!({"gcode_state": "RUNNING", "print_error": 0x0300_8016});
    assert!(errors(&running).is_empty());
    let idle = json!({"gcode_state": "IDLE", "print_error": 0x0300_8016});
    assert!(errors(&idle).is_empty());
}

#[test]
fn a_cancelled_job_and_no_error_raise_nothing() {
    assert!(errors(&json!({"gcode_state": "FAILED", "print_error": 0x0300_400C})).is_empty());
    assert!(errors(&json!({"gcode_state": "FAILED", "print_error": "0300400C"})).is_empty());
    assert!(errors(&json!({"gcode_state": "PAUSE", "print_error": 0, "hms": []})).is_empty());
}

#[test]
fn a_value_larger_than_a_print_error_is_ignored() {
    assert!(errors(&json!({"gcode_state": "PAUSE", "print_error": "0103008016"})).is_empty());
}
