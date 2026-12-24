//! What an AMS's drying reports write to `ams_drying_runs` and `ams_drying_spots`, against a
//! disposable database. No AMS 3H report taken while drying has been published, so these reports
//! are built to the fields Bambu Studio reads.

use sea_query::{Expr, Order, Query};
use serde_json::Value;
use serde_json::json;

use super::*;
use crate::{database::query_pool, test_database::Database};
use prism3d_contracts::machines::materials_v1::{
    AmsDryingInterval, DryingState, MaterialFact, MaterialsReader, bind_filament_materials,
};

async fn published(pool: &Pool) -> Vec<AmsDryingInterval> {
    let (grant, access) = bind_filament_materials();
    let reader = crate::MaterialsPort::new(pool.clone(), access);
    reader
        .read_changes(&grant, None)
        .await
        .unwrap()
        .changes()
        .iter()
        .filter_map(|change| match &change.fact {
            MaterialFact::AmsDrying(interval) => Some(interval.clone()),
            MaterialFact::Occupancy(_) => None,
        })
        .collect()
}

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

async fn runs(pool: &Pool) -> Vec<Recorded> {
    let query = Query::select()
        .columns(["unit_name", "temperature_celsius", "started_at", "ended_at"])
        .from("ams_drying_runs")
        .order_by("started_at", Order::Asc)
        .take();
    query_pool!(pool, query, query_as_with, fetch_all).expect("runs")
}

#[derive(Debug, PartialEq, sqlx::FromRow)]
struct Present {
    position: i32,
    tag: Option<String>,
    material: Option<String>,
    present_from: DateTime<Utc>,
    present_until: Option<DateTime<Utc>>,
}

async fn spots(pool: &Pool) -> Vec<Present> {
    let query = Query::select()
        .columns([
            "position",
            "tag",
            "material",
            "present_from",
            "present_until",
        ])
        .from("ams_drying_spots")
        .order_by_columns([("present_from", Order::Asc), ("position", Order::Asc)])
        .take();
    query_pool!(pool, query, query_as_with, fetch_all).expect("spots")
}

async fn database() -> (Database, Uuid) {
    let db = Database::new().await;
    let printer = Uuid::new_v4();
    let query = Query::insert()
        .into_table("printers")
        .columns(["id", "name", "model"])
        .values_panic([Expr::val(printer), Expr::val("h3c"), Expr::val("H2C")])
        .take();
    query_pool!(&db.pool, query, query_with, execute).expect("printer");
    (db, printer)
}

enum Refuse {
    End,
    SpotEight,
}

impl Refuse {
    async fn set(&self, pool: &Pool, active: bool) {
        match pool {
            Pool::Postgres(pool) => {
                let statement = match (self, active) {
                    (Self::End, true) => {
                        "alter table ams_drying_runs add constraint refuse_ends check (ended_at is null)"
                    }
                    (Self::End, false) => "alter table ams_drying_runs drop constraint refuse_ends",
                    (Self::SpotEight, true) => {
                        "alter table ams_drying_spots add constraint refuse_eight check (position <> 8)"
                    }
                    (Self::SpotEight, false) => {
                        "alter table ams_drying_spots drop constraint refuse_eight"
                    }
                };
                sqlx::query(sqlx::AssertSqlSafe(statement))
                    .execute(pool)
                    .await
                    .unwrap();
            }
            Pool::Sqlite(pool) => {
                let statement = match (self, active) {
                    (Self::End, true) => {
                        "create trigger refuse_ends before update on ams_drying_runs \
                         when new.ended_at is not null begin select raise(abort, 'test stop'); end"
                    }
                    (Self::End, false) => "drop trigger refuse_ends",
                    (Self::SpotEight, true) => {
                        "create trigger refuse_eight before insert on ams_drying_spots \
                         when new.position = 8 begin select raise(abort, 'test spot'); end"
                    }
                    (Self::SpotEight, false) => "drop trigger refuse_eight",
                };
                sqlx::query(sqlx::AssertSqlSafe(statement))
                    .execute(pool)
                    .await
                    .unwrap();
            }
        }
    }
}

#[tokio::test]
async fn an_ams_3h_runs_survives_restart_but_spool_visits_do_not_bridge_the_gap() {
    let (db, printer) = database().await;
    let pool = &db.pool;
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
    assert_eq!(
        spots(pool).await.len(),
        4,
        "visits on both sides of the interruption"
    );
    restarted
        .after_poll(pool, printer, &poll(&h3c("40", 55)))
        .await;
    let ended = runs(pool).await;
    let end = ended[0].ended_at.expect("stopping ends the run");
    assert!(end >= started[0].started_at);
    let intervals = published(pool).await;
    let uncertain: Vec<_> = intervals
        .iter()
        .filter(|interval| matches!(interval.state, DryingState::UncertainAfter(_)))
        .collect();
    assert_eq!(uncertain.len(), 4);
    assert!(
        uncertain.iter().all(|interval| {
            matches!(interval.state, DryingState::UncertainAfter(at) if at < end)
        })
    );
    restarted
        .after_poll(pool, printer, &poll(&h3c("00", -1)))
        .await;
    assert_eq!(runs(pool).await.len(), 1, "no new run once it stopped");
}

#[tokio::test]
async fn a_spool_taken_out_or_swapped_mid_run_ends_its_time_and_one_put_in_starts_there() {
    let (db, printer) = database().await;
    let pool = &db.pool;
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
    let (db, printer) = database().await;
    let pool = &db.pool;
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

/// The AMS 2 Pro with status `info` and a spool in position 1 only.
fn one_spool(info: &str) -> Value {
    pro(
        info,
        [("PLA", Some(TAG_A)), ("", None), ("", None), ("", None)],
    )
}

/// The printer's report once the AMS is no longer listed.
fn no_ams() -> Value {
    json!({"print": {"ams": {"ams": []}}})
}

async fn open_spots(pool: &Pool) -> usize {
    spots(pool)
        .await
        .iter()
        .filter(|spot| spot.present_until.is_none())
        .count()
}

#[tokio::test]
async fn an_ams_no_longer_listed_ends_its_spools_time_and_a_spool_back_counts_only_from_then() {
    let (db, printer) = database().await;
    let pool = &db.pool;
    let mut drying = Drying::default();
    drying
        .after_poll(pool, printer, &poll(&one_spool("1023")))
        .await;
    assert!(matches!(published(pool).await[0].state, DryingState::Open));

    // An unavailable printer or unknown positions interrupt participation;
    // neither says the dryer stopped.
    drying
        .after_poll(pool, printer, &PrinterStatus::unavailable())
        .await;
    let mut unknown = poll(&no_ams());
    if let Some(readings) = unknown.readings.as_mut() {
        readings.positions = None;
    }
    drying.after_poll(pool, printer, &unknown).await;
    assert_eq!(open_spots(pool).await, 0);
    assert!(matches!(
        published(pool).await[1].state,
        DryingState::UncertainAfter(_)
    ));

    // The AMS is unplugged mid-run: the run goes on, but its spool is no longer drying.
    drying.after_poll(pool, printer, &poll(&no_ams())).await;
    assert_eq!(open_spots(pool).await, 0);
    assert_eq!(runs(pool).await[0].ended_at, None);

    // Back and still drying: the spool counts again from now, not while it was away.
    drying
        .after_poll(pool, printer, &poll(&one_spool("1023")))
        .await;
    let present = spots(pool).await;
    assert_eq!(present.len(), 2);
    let away = present[0].present_until.expect("ended while away");
    assert!(
        present[1].present_from > away,
        "its absence is not drying time"
    );
    assert_eq!(runs(pool).await.len(), 1, "the same run");
}

#[tokio::test]
async fn a_run_restored_after_a_restart_is_checked_against_a_report_without_its_ams() {
    let (db, printer) = database().await;
    let pool = &db.pool;
    let started = DateTime::from_timestamp_micros(1_704_067_200_123_456).unwrap();
    let restarted_at = DateTime::from_timestamp_micros(1_704_067_200_123_789).unwrap();
    let mut drying = Drying::default();
    drying
        .record_at(pool, printer, &poll(&one_spool("1023")), started, true)
        .await
        .unwrap();
    let mut restarted = Drying::default();
    restarted
        .record_at(pool, printer, &poll(&no_ams()), restarted_at, true)
        .await
        .unwrap();
    let recorded = runs(pool).await;
    assert_eq!(recorded[0].started_at, started);
    assert_eq!(recorded[0].ended_at, None);
    let present = spots(pool).await;
    assert_eq!(present[0].present_from, started);
    assert_eq!(present[0].present_until, Some(started));
}

#[tokio::test]
async fn a_run_whose_stop_was_not_written_is_not_reopened_by_a_later_run() {
    let (db, printer) = database().await;
    let pool = &db.pool;
    let mut drying = Drying::default();
    drying
        .after_poll(pool, printer, &poll(&one_spool("1023")))
        .await;
    // The database refuses to end a run for a while.
    Refuse::End.set(pool, true).await;
    drying
        .after_poll(pool, printer, &poll(&one_spool("1033")))
        .await;
    drying
        .after_poll(pool, printer, &poll(&one_spool("1023")))
        .await;
    assert_eq!(runs(pool).await.len(), 1, "nothing written yet");
    Refuse::End.set(pool, false).await;
    drying
        .after_poll(pool, printer, &poll(&one_spool("1023")))
        .await;
    let recorded = runs(pool).await;
    assert_eq!(
        recorded.len(),
        2,
        "the drying after the stop is a run of its own"
    );
    let stopped = recorded[0]
        .ended_at
        .expect("the stop was written once allowed");
    assert!(stopped < recorded[1].started_at);
    assert_eq!(recorded[1].ended_at, None);
    let first = &spots(pool).await[0];
    assert_eq!(
        first.present_until,
        Some(stopped),
        "not extended past its stop"
    );
}

#[path = "drying_tests/changes.rs"]
mod changes;
