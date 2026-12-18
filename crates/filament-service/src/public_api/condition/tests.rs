use rust_decimal::Decimal;
use serde_json::json;
use uuid::Uuid;

use super::report_of;
use super::weighing_of;
use crate::client_usage::Amount;

fn pointers(problem: &super::Problem) -> Vec<String> {
    problem.body()["errors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|error| error["pointer"].as_str().unwrap().to_string())
        .collect()
}

#[test]
fn a_report_is_read_by_weight_or_by_length_with_its_print() {
    let client = Uuid::new_v4();
    let report = report_of(
        &json!({
            "amount": { "value": 0.05, "unit": "kg" },
            "report_id": "r-1",
            "print": { "id": "job-7", "name": "Benchy", "printer": "Voron", "outcome": "finished" }
        }),
        client,
    )
    .map_err(|_| "refused")
    .unwrap();
    assert_eq!(report.amount, Amount::Grams(50.0));
    assert_eq!(report.id.as_deref(), Some("r-1"));
    let print = report.print.unwrap();
    assert_eq!(
        (print.id.as_str(), print.outcome.as_deref()),
        ("job-7", Some("finished"))
    );

    let by_length = report_of(&json!({ "amount": { "value": 2, "unit": "m" } }), client)
        .map_err(|_| "refused")
        .unwrap();
    assert_eq!(by_length.amount, Amount::Millimeters(2000.0));
    assert!(by_length.id.is_none() && by_length.print.is_none());
}

#[test]
fn each_wrong_part_of_a_report_is_named() {
    let client = Uuid::new_v4();
    let refused = report_of(
        &json!({
            "amount": { "value": 0, "unit": "g" },
            "report_id": "",
            "print": { "name": " ", "outcome": "paused", "colour": "red" },
            "spool": "K7Q2M"
        }),
        client,
    )
    .err()
    .unwrap();
    let wrong = pointers(&refused);
    for pointer in [
        "#/amount",
        "#/report_id",
        "#/print/id",
        "#/print/name",
        "#/print/outcome",
        "#/print/colour",
        "#/spool",
    ] {
        assert!(
            wrong.iter().any(|found| found == pointer),
            "{pointer} in {wrong:?}"
        );
    }
    let unit = report_of(&json!({ "amount": { "value": 3, "unit": "yd" } }), client)
        .err()
        .unwrap();
    assert_eq!(pointers(&unit), ["#/amount"]);
    assert_eq!(
        pointers(&report_of(&json!([]), client).err().unwrap()),
        ["#"]
    );
}

#[test]
fn a_weighing_with_the_spool_is_a_scale_reading_and_without_it_what_is_left() {
    let whole =
        weighing_of(&json!({ "weight": { "value": 1, "unit": "lb" }, "includes_spool": true }))
            .map_err(|_| "refused")
            .unwrap();
    assert_eq!(whole.scale_grams, Some("453.592".parse().unwrap()));
    assert_eq!(whole.remaining_grams, None);
    let net =
        weighing_of(&json!({ "weight": { "value": 640, "unit": "g" }, "includes_spool": false }))
            .map_err(|_| "refused")
            .unwrap();
    assert_eq!(
        (net.scale_grams, net.remaining_grams),
        (None, Some(Decimal::from(640)))
    );
}

#[test]
fn each_wrong_part_of_a_weighing_is_named() {
    let refused = weighing_of(&json!({ "weight": { "value": -1, "unit": "g" }, "scale": 1 }))
        .err()
        .unwrap();
    let wrong = pointers(&refused);
    for pointer in ["#/weight", "#/includes_spool", "#/scale"] {
        assert!(
            wrong.iter().any(|found| found == pointer),
            "{pointer} in {wrong:?}"
        );
    }
    let huge =
        weighing_of(&json!({ "weight": { "value": 1e30, "unit": "g" }, "includes_spool": false }))
            .err()
            .unwrap();
    assert_eq!(pointers(&huge), ["#/weight"]);
    let unit =
        weighing_of(&json!({ "weight": { "value": 1, "unit": "stone" }, "includes_spool": true }))
            .err()
            .unwrap();
    assert_eq!(pointers(&unit), ["#/weight"]);
}
