use chrono::DateTime;
use chrono::Utc;
use filament::spool_code::SpoolCode;
use serde_json::json;
use uuid::Uuid;

use super::correction;
use super::new_run;
use crate::drying::NewRun;
use crate::drying::Timing;
use crate::public_api::drying_runs::Row;
use crate::public_api::problem::Problem;

fn pointers(problem: &Problem) -> Vec<String> {
    problem.body()["errors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|error| error["pointer"].as_str().unwrap().to_string())
        .collect()
}

fn started() -> DateTime<Utc> {
    "2026-12-10T20:00:00Z".parse().unwrap()
}

fn row() -> Row {
    Row {
        id: Uuid::new_v4(),
        source: "person".to_string(),
        started_at: started(),
        duration_seconds: Some(4 * 3600),
        temperature_celsius: Some(50),
        target_seconds: None,
        target_temperature_celsius: None,
        peak_temperature_celsius: None,
        place_code: None,
        place_name: None,
        notes: Some("Oven".to_string()),
        updated_at: started(),
        spools: vec!["K7Q2M".to_string()],
        total: 1,
    }
}

#[test]
fn a_new_run_is_read_in_the_units_it_is_sent_in() {
    let form = json!({
        "spools": ["k7q2m", "R4T9X"],
        "place": "d4x",
        "started_at": "2026-12-10T20:00:00Z",
        "temperature": { "value": 122, "unit": "F" },
        "duration": { "value": 4, "unit": "h" },
        "notes": " lid open "
    });
    let run = new_run(&form).map_err(|_| "refused").unwrap();
    let timing = |temperature_celsius, hours| Timing {
        temperature_celsius,
        hours,
        started_at: started(),
    };
    let code = |code: &str| SpoolCode::from(code.to_string());
    assert_eq!(
        run,
        NewRun::new(
            Some("d4x".to_string()),
            vec![code("K7Q2M"), code("R4T9X")],
            timing(50, 4.0),
            Some("lid open".to_string()),
        )
    );
    let somewhere = json!({
        "spools": ["K7Q2M"], "place": null, "started_at": "2026-12-10T20:00:00Z",
        "temperature": { "value": 45, "unit": "C" }, "duration": { "value": 90, "unit": "min" }
    });
    assert_eq!(
        new_run(&somewhere).map_err(|_| "refused").unwrap(),
        NewRun::new(None, vec![code("K7Q2M")], timing(45, 1.5), None)
    );
}

#[test]
fn each_wrong_part_of_a_new_run_is_named() {
    let form = json!({
        "spools": [],
        "place": 3,
        "started_at": "yesterday",
        "temperature": { "value": 1e9, "unit": "C" },
        "duration": { "value": 4, "unit": "days" },
        "notes": 4,
        "dryer": "D4X"
    });
    let wrong = pointers(&new_run(&form).err().unwrap());
    for pointer in [
        "#/spools",
        "#/place",
        "#/started_at",
        "#/temperature",
        "#/duration",
        "#/notes",
        "#/dryer",
    ] {
        assert!(
            wrong.iter().any(|found| found == pointer),
            "{pointer} in {wrong:?}"
        );
    }
    assert_eq!(pointers(&new_run(&json!("run")).err().unwrap()), ["#"]);
}

#[test]
fn a_correction_keeps_what_it_leaves_out_and_clears_notes_set_to_null() {
    let (timing, notes) = correction(
        &json!({ "duration": { "value": 300, "unit": "min" }, "notes": null }),
        &row(),
    )
    .map_err(|_| "refused")
    .unwrap();
    assert_eq!(timing.hours, 5.0);
    assert_eq!(timing.temperature_celsius, 50);
    assert_eq!(timing.started_at, started());
    assert_eq!(notes, Some(None));

    let (timing, notes) = correction(
        &json!({ "temperature": { "value": 55, "unit": "C" }, "started_at": "2026-12-11T08:00:00+01:00" }),
        &row(),
    )
    .map_err(|_| "refused")
    .unwrap();
    assert_eq!(timing.temperature_celsius, 55);
    assert_eq!(timing.hours, 4.0);
    assert_eq!(timing.started_at.to_rfc3339(), "2026-12-11T07:00:00+00:00");
    assert_eq!(notes, None);
}

#[test]
fn each_wrong_part_of_a_correction_is_named() {
    let patch = json!({ "started_at": null, "temperature": "hot", "notes": [], "spools": [] });
    let wrong = pointers(&correction(&patch, &row()).err().unwrap());
    for pointer in ["#/started_at", "#/temperature", "#/notes", "#/spools"] {
        assert!(
            wrong.iter().any(|found| found == pointer),
            "{pointer} in {wrong:?}"
        );
    }
    assert_eq!(
        pointers(&correction(&json!(1), &row()).err().unwrap()),
        ["#"]
    );
}
