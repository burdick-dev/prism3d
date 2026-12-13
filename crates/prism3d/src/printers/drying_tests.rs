//! What an AMS's drying reports write to `ams_drying_runs` and `ams_drying_spots`, against a
//! disposable Postgres. No AMS 3H report taken while drying has been published, so these reports
//! are built to the fields Bambu Studio reads.

use serde_json::Value;
use serde_json::json;

use super::*;

const TAG_A: &str = "A1B2C3D4E5F60718293A4B5C6D7E8F90";
const TAG_B: &str = "0718293A4B5C6D7E8F90A1B2C3D4E5F6";
const TAG_C: &str = "11112222333344445555666677778888";

/// An H3C's AMS 3H, whose drying zone holds positions 6 and 8, with the zone's status `info`, a
/// tagged spool in positions 1 and 6, and an untagged one in position 8.
fn h3c(info: &str, temperature: i32) -> Value {
    let trays: Vec<Value> = (0..9)
        .map(|id| match id {
            0 | 5 => json!({"id": id.to_string(), "tray_type": "PLA", "tray_uuid": TAG_A}),
            7 => json!({"id": "7", "tray_type": "PETG", "tray_color": "FF8800FF"}),
            _ => json!({"id": id.to_string(), "tray_type": ""}),
        })
        .collect();
    json!({"print": {"ams": {"ams": [{"id": "32", "sn": "3H0000000000001", "tray": trays, "zone_info": [
        {"zone_id": 0, "zone_slots": [5, 7], "info": info, "dry_time": 300,
         "dry_setting": {"dry_temperature": temperature, "dry_duration": 8}},
        {"zone_id": 1, "zone_slots": [0, 1, 2, 3, 4, 6, 8], "info": "20", "dry_time": 300}
    ]}]}}})
}

/// An AMS 2 Pro with the status `info` and `trays`, each a material and an RFID tag or none.
fn pro(info: &str, trays: [(&str, Option<&str>); 4]) -> Value {
    let trays: Vec<Value> = trays
        .iter()
        .enumerate()
        .map(|(id, (material, tag))| {
            json!({"id": id.to_string(), "tray_type": material, "tray_color": "1F4FBFFF",
                   "tray_uuid": tag.unwrap_or("00000000000000000000000000000000")})
        })
        .collect();
    json!({"print": {"ams": {"ams": [{"id": "0", "info": info, "sn": "19C06A510600123",
        "dry_setting": {"dry_temperature": 65}, "tray": trays}]}}})
}

fn poll(report: &Value) -> PrinterStatus {
    crate::printers::bambu::parse_report(report)
}

#[derive(Debug, PartialEq, sqlx::FromRow)]
struct Recorded {
    unit_name: String,
    temperature_celsius: Option<i32>,
    started_at: DateTime<Utc>,
    ended_at: Option<DateTime<Utc>>,
}

async fn runs(pool: &PgPool) -> Vec<Recorded> {
    sqlx::query_as(
        "select unit_name, temperature_celsius, started_at, ended_at from ams_drying_runs \
         order by started_at",
    )
    .fetch_all(pool)
    .await
    .expect("runs")
}

#[derive(Debug, PartialEq, sqlx::FromRow)]
struct Present {
    position: i32,
    tag: Option<String>,
    material: Option<String>,
    present_from: DateTime<Utc>,
    present_until: Option<DateTime<Utc>>,
}

async fn spots(pool: &PgPool) -> Vec<Present> {
    sqlx::query_as(
        "select position, tag, material, present_from, present_until from ams_drying_spots \
         order by present_from, position",
    )
    .fetch_all(pool)
    .await
    .expect("spots")
}

async fn database() -> (test_support::Postgres, Uuid) {
    let postgres = test_support::postgres().await;
    crate::migrate(&postgres.pool).await.expect("migrate");
    let printer = Uuid::new_v4();
    sqlx::query("insert into printers (id, name, model) values ($1, 'h3c', 'H2C')")
        .bind(printer)
        .execute(&postgres.pool)
        .await
        .expect("printer");
    (postgres, printer)
}

#[tokio::test]
async fn an_ams_3h_run_credits_its_drying_zone_and_survives_a_restart_until_it_stops() {
    let (postgres, printer) = database().await;
    let pool = &postgres.pool;
    let mut drying = Drying::default();
    drying
        .after_poll(pool, printer, &poll(&h3c("00", -1)))
        .await;
    assert!(runs(pool).await.is_empty(), "not drying: no run");
    drying
        .after_poll(pool, printer, &poll(&h3c("21", 55)))
        .await;
    let started = runs(pool).await;
    assert_eq!(started.len(), 1);
    assert_eq!(
        (
            started[0].unit_name.as_str(),
            started[0].temperature_celsius,
            started[0].ended_at
        ),
        ("AMS 3H", Some(55), None),
        "recorded from the start, with no end yet"
    );
    let present: Vec<_> = spots(pool)
        .await
        .into_iter()
        .map(|spot| (spot.position, spot.tag, spot.material, spot.present_until))
        .collect();
    assert_eq!(
        present,
        [
            (6, Some(TAG_A.to_string()), Some("PLA".to_string()), None),
            (8, None, Some("PETG".to_string()), None)
        ],
        "only the drying zone's spools; position 1 is not dried"
    );

    // The printer service restarts mid-run, and a factory test status says nothing.
    let mut restarted = Drying::default();
    restarted
        .after_poll(pool, printer, &poll(&h3c("70", 55)))
        .await;
    restarted
        .after_poll(pool, printer, &poll(&h3c("22", 55)))
        .await;
    restarted
        .after_poll(pool, printer, &PrinterStatus::unavailable())
        .await;
    // A report without positions says nothing about the spools.
    let mut unplaced = poll(&h3c("22", 55));
    if let Some(readings) = unplaced.readings.as_mut() {
        readings.positions = None;
    }
    restarted.after_poll(pool, printer, &unplaced).await;
    assert_eq!(runs(pool).await.len(), 1, "the same run carries on");
    assert_eq!(spots(pool).await.len(), 2);
    restarted
        .after_poll(pool, printer, &poll(&h3c("40", 55)))
        .await;
    let ended = runs(pool).await;
    let end = ended[0].ended_at.expect("stopping ends the run");
    assert!(end >= started[0].started_at);
    assert!(
        spots(pool)
            .await
            .iter()
            .all(|spot| spot.present_until == Some(end)),
        "each spool was there until the run ended"
    );
    restarted
        .after_poll(pool, printer, &poll(&h3c("00", -1)))
        .await;
    assert_eq!(runs(pool).await.len(), 1, "no new run once it stopped");
}

#[tokio::test]
async fn a_spool_taken_out_or_swapped_mid_run_ends_its_time_and_one_put_in_starts_there() {
    let (postgres, printer) = database().await;
    let pool = &postgres.pool;
    let mut drying = Drying::default();
    let first = [
        ("PLA", Some(TAG_A)),
        ("PETG", None),
        ("", None),
        ("PLA", None),
    ];
    drying
        .after_poll(pool, printer, &poll(&pro("1023", first)))
        .await;
    let moved = [
        ("", None),
        ("PETG", None),
        ("PLA", Some(TAG_B)),
        ("ABS", Some(TAG_C)),
    ];
    drying
        .after_poll(pool, printer, &poll(&pro("1023", moved)))
        .await;
    drying
        .after_poll(pool, printer, &poll(&pro("1033", moved)))
        .await;
    let run = &runs(pool).await[0];
    let (start, end) = (run.started_at, run.ended_at.expect("cooling ends the run"));
    assert_eq!(run.unit_name, "AMS 2 Pro");
    let present = spots(pool).await;
    let at = |position: i32, material: &str| {
        present
            .iter()
            .find(|spot| spot.position == position && spot.material.as_deref() == Some(material))
            .map(|spot| (spot.present_from == start, spot.present_until == Some(end)))
            .expect("spot")
    };
    assert_eq!(at(1, "PLA"), (true, false), "taken out mid-run");
    assert_eq!(at(2, "PETG"), (true, true), "there all along");
    assert_eq!(at(3, "PLA"), (false, true), "put in mid-run");
    assert_eq!(at(4, "PLA"), (true, false), "swapped for another spool");
    assert_eq!(at(4, "ABS"), (false, true));
    assert_eq!(present.len(), 5);
}

#[tokio::test]
async fn a_new_set_temperature_mid_run_is_the_runs_and_a_unit_that_cannot_dry_records_nothing() {
    let (postgres, printer) = database().await;
    let pool = &postgres.pool;
    let mut drying = Drying::default();
    drying
        .after_poll(pool, printer, &poll(&h3c("21", 55)))
        .await;
    drying
        .after_poll(pool, printer, &poll(&h3c("21", 60)))
        .await;
    assert_eq!(runs(pool).await[0].temperature_celsius, Some(60));

    let lite = json!({"print": {"ams": {"ams": [{"id": "0", "info": "2002", "tray": []}]}}});
    let mut other = Drying::default();
    other.after_poll(pool, Uuid::new_v4(), &poll(&lite)).await;
    assert_eq!(runs(pool).await.len(), 1);
    // A printer removed meanwhile: the write fails, and is only logged.
    let mut removed = Drying::default();
    removed
        .after_poll(pool, Uuid::new_v4(), &poll(&h3c("21", 55)))
        .await;
    assert_eq!(runs(pool).await.len(), 1);
}
