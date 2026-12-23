//! What each poll writes to `printer_positions`, against a disposable Postgres.

use prism3d_contracts::machines::materials_v1::{
    MaterialFact, MaterialsReader, Occupancy, bind_filament_materials,
};
use serde_json::json;
use sqlx::types::chrono::DateTime;
use sqlx::types::chrono::Utc;

use super::*;
use crate::printers::status::Readings;

/// A Bambu report as the printer service reads it: one AMS with a serial and two trays, and an
/// H2's two external holders, both empty.
fn report(first_tray: &str) -> serde_json::Value {
    json!({"print": {
        "ams": {"ams": [{"id": "0", "info": "1003", "sn": "19C06A510600123", "tray": [
            {"id": "0", "tray_type": first_tray, "tray_color": "FF8800FF", "tray_uuid": "A1B2C3D4E5F60718293A4B5C6D7E8F90"},
            {"id": "1", "tray_type": ""}
        ]}]},
        "vir_slot": [{"id": "255", "tray_type": ""}, {"id": "254", "tray_type": ""}]
    }})
}

fn poll(report: &serde_json::Value) -> PrinterStatus {
    crate::printers::bambu::parse_report(report)
}

#[derive(Debug, PartialEq, sqlx::FromRow)]
struct Row {
    holder: String,
    unit_serial: Option<String>,
    label: Option<String>,
    position: i32,
    attached: bool,
    loaded: bool,
    unreported: bool,
    material: Option<String>,
    tag: Option<String>,
    remaining: Option<f64>,
    seen_at: DateTime<Utc>,
}

async fn rows(pool: &PgPool) -> Vec<Row> {
    sqlx::query_as(
        "select holder, unit_serial, label, position, attached, loaded, unreported, \
         material, tag, remaining, seen_at \
         from printer_positions order by holder, position",
    )
    .fetch_all(pool)
    .await
    .expect("rows")
}

async fn database() -> (test_support::Postgres, Uuid) {
    let postgres = test_support::postgres().await;
    crate::migrate(&postgres.pool).await.expect("migrate");
    let printer = Uuid::new_v4();
    sqlx::query("insert into printers (id, name, model) values ($1, 'H2D Workshop', 'H2D')")
        .bind(printer)
        .execute(&postgres.pool)
        .await
        .expect("printer");
    (postgres, printer)
}

#[tokio::test]
async fn upgrading_marks_existing_prusalink_holders_unreported_before_the_next_poll() {
    let postgres = test_support::postgres().await;
    let pool = &postgres.pool;
    sqlx::migrate!("../../../crates/prism3d/migrations")
        .run_to(49, pool)
        .await
        .unwrap();
    sqlx::query(
        "insert into printers (id, name, protocol) values \
         (gen_random_uuid(), 'Core One', 'prusalink'), (gen_random_uuid(), 'X1C', 'bambu')",
    )
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "insert into printer_positions (printer_id, holder, label, position) \
         select id, 'external', 'External', 1 from printers",
    )
    .execute(pool)
    .await
    .unwrap();

    crate::migrate(pool).await.unwrap();
    let holders: Vec<(String, bool, Option<f64>)> = sqlx::query_as(
        "select protocol, unreported, remaining from printer_positions \
         join printers on printers.id = printer_id order by protocol",
    )
    .fetch_all(pool)
    .await
    .unwrap();
    assert_eq!(
        holders,
        [
            ("bambu".to_string(), false, None),
            ("prusalink".to_string(), true, None),
        ]
    );
}

#[tokio::test]
async fn a_bambu_report_records_each_ams_position_and_its_empty_external_holders() {
    let (postgres, printer) = database().await;
    let mut positions = Positions::default();
    positions
        .after_poll(&postgres.pool, printer, &poll(&report("PLA")))
        .await;
    let rows = rows(&postgres.pool).await;
    let named: Vec<_> = rows
        .iter()
        .map(|row| {
            (
                row.holder.as_str(),
                row.position,
                row.label.as_deref(),
                row.loaded,
            )
        })
        .collect();
    assert_eq!(
        named,
        [
            ("ams:0", 1, None, true),
            ("ams:0", 2, None, false),
            ("external:254", 1, Some("External left"), false),
            ("external:255", 1, Some("External right"), false),
        ]
    );
    assert_eq!(rows[0].unit_serial.as_deref(), Some("19C06A510600123"));
    assert_eq!(rows[0].material.as_deref(), Some("PLA"));
    assert_eq!(
        rows[0].tag.as_deref(),
        Some("A1B2C3D4E5F60718293A4B5C6D7E8F90")
    );
    assert!(rows.iter().all(|row| row.attached));
}

#[tokio::test]
async fn only_a_change_of_content_moves_when_it_was_seen() {
    let (postgres, printer) = database().await;
    let mut positions = Positions::default();
    positions
        .after_poll(&postgres.pool, printer, &poll(&report("PLA")))
        .await;
    let first = rows(&postgres.pool).await;
    // A session that already wrote this report writes nothing, so a row changed meanwhile stays.
    sqlx::query("update printer_positions set material = 'marked'")
        .execute(&postgres.pool)
        .await
        .expect("mark");
    positions
        .after_poll(&postgres.pool, printer, &poll(&report("PLA")))
        .await;
    assert!(
        rows(&postgres.pool)
            .await
            .iter()
            .all(|row| row.material.as_deref() == Some("marked")),
        "an unchanged report writes nothing"
    );
    // A new session writes the same report again; only what differs from the table moves.
    write(&postgres.pool, printer, &positions_of(&report("PLA")))
        .await
        .expect("write");
    let again = rows(&postgres.pool).await;
    assert!(
        again[0].seen_at > first[0].seen_at,
        "the marked row changed back"
    );
    positions
        .after_poll(&postgres.pool, printer, &poll(&report("PETG")))
        .await;
    let changed = rows(&postgres.pool).await;
    assert_eq!(changed[0].material.as_deref(), Some("PETG"));
    assert!(
        changed[0].seen_at > again[0].seen_at,
        "new content, new time"
    );
    assert_eq!(
        changed[1].seen_at, again[1].seen_at,
        "an empty tray that stayed empty keeps its time"
    );
}

fn positions_of(report: &serde_json::Value) -> Vec<Position> {
    poll(report)
        .readings
        .and_then(|readings| readings.positions)
        .expect("positions")
}

#[tokio::test]
async fn a_unit_no_longer_reported_is_not_attached_and_an_unreachable_printer_changes_nothing() {
    let (postgres, printer) = database().await;
    let mut positions = Positions::default();
    positions
        .after_poll(&postgres.pool, printer, &poll(&report("PLA")))
        .await;
    positions
        .after_poll(&postgres.pool, printer, &PrinterStatus::unavailable())
        .await;
    assert!(rows(&postgres.pool).await.iter().all(|row| row.attached));

    let mut unplugged = report("PLA");
    unplugged["print"]["ams"]["ams"] = json!([]);
    positions
        .after_poll(&postgres.pool, printer, &poll(&unplugged))
        .await;
    let rows = rows(&postgres.pool).await;
    let attached: Vec<_> = rows
        .iter()
        .map(|row| (row.holder.as_str(), row.attached, row.loaded))
        .collect();
    assert_eq!(
        attached,
        [
            ("ams:0", false, true),
            ("ams:0", false, false),
            ("external:254", true, false),
            ("external:255", true, false),
        ],
        "the unit keeps its rows and what it last held"
    );
    let none = PrinterStatus {
        readings: Some(Readings::default()),
        ..poll(&unplugged)
    };
    positions.after_poll(&postgres.pool, printer, &none).await;
    assert_eq!(
        self::rows(&postgres.pool).await.len(),
        4,
        "a printer that does not report its holders changes nothing"
    );
}

#[tokio::test]
async fn an_ams_reported_by_another_printer_leaves_the_one_that_went_offline() {
    let (postgres, offline) = database().await;
    let other = Uuid::new_v4();
    sqlx::query("insert into printers (id, name, model) values ($1, 'X1C', 'X1C')")
        .bind(other)
        .execute(&postgres.pool)
        .await
        .expect("printer");
    write(&postgres.pool, offline, &positions_of(&report("PLA")))
        .await
        .expect("write");
    // The first printer goes offline without saying the AMS left, and the AMS is plugged into
    // the other.
    write(&postgres.pool, other, &positions_of(&report("PLA")))
        .await
        .expect("write");
    let attached: Vec<(Uuid, bool)> = sqlx::query_as(
        "select distinct printer_id, attached from printer_positions where holder = 'ams:0'",
    )
    .fetch_all(&postgres.pool)
    .await
    .expect("rows");
    assert!(attached.contains(&(offline, false)), "{attached:?}");
    assert!(attached.contains(&(other, true)), "{attached:?}");
    assert_eq!(attached.len(), 2);
}

#[tokio::test]
async fn a_reader_recovers_intermediate_positions_without_a_notice() {
    let (postgres, printer) = database().await;
    let (grant, access) = bind_filament_materials();
    let reader = crate::MaterialsPort::new(postgres.pool.clone(), access);
    let start = reader.read_changes(&grant, None).await.unwrap().next();
    write(&postgres.pool, printer, &positions_of(&report("PLA")))
        .await
        .unwrap();
    write(&postgres.pool, printer, &positions_of(&report("")))
        .await
        .unwrap();
    let page = reader.read_changes(&grant, Some(start)).await.unwrap();
    let slot: Vec<_> = page
        .changes()
        .iter()
        .filter_map(|change| match &change.fact {
            MaterialFact::Occupancy(fact)
                if fact.position.holder.as_ref() == "ams:0" && fact.position.slot.get() == 1 =>
            {
                Some(fact)
            }
            _ => None,
        })
        .collect();
    assert_eq!(slot.len(), 2);
    assert!(matches!(slot[0].state, Occupancy::Loaded { tag: Some(_) }));
    assert_eq!(slot[1].state, Occupancy::Empty);
    assert_ne!(slot[0].id, slot[1].id);
    assert_eq!(
        reader
            .read_changes(&grant, Some(start))
            .await
            .unwrap()
            .changes(),
        page.changes(),
    );
}

#[tokio::test]
async fn a_position_reported_twice_is_stored_once_as_its_last_report() {
    let (postgres, printer) = database().await;
    let mut reported = positions_of(&report("PLA"));
    reported.extend(positions_of(&report("PETG")));
    write(&postgres.pool, printer, &reported)
        .await
        .expect("a repeated position does not stop the write");
    let rows = rows(&postgres.pool).await;
    assert_eq!(rows.len(), 4);
    assert_eq!(rows[0].material.as_deref(), Some("PETG"));
}

/// An H3C's report: an AMS 3H, and the nine bypass feeds `vir_slot` names, all empty.
fn h3c_report() -> serde_json::Value {
    let bypasses: Vec<_> = (247..=255)
        .map(|id| json!({"id": id.to_string(), "tray_type": ""}))
        .collect();
    json!({"print": {
        "ams": {"ams": [{"id": "32", "sn": "19C06A510600456", "tray": [
            {"id": "0", "tray_type": "PLA"}, {"id": "1", "tray_type": ""}
        ]}]},
        "vir_slot": bypasses
    }})
}

#[tokio::test]
async fn an_h3c_tool_ones_position_carries_a_note_that_its_spool_may_be_on_the_external_holder() {
    let (postgres, printer) = database().await;
    let mut positions = Positions::default();
    positions
        .after_poll(&postgres.pool, printer, &poll(&h3c_report()))
        .await;
    let notes: Vec<(String, i32, Option<String>)> = sqlx::query_as(
        "select holder, position, note from printer_positions order by holder, position",
    )
    .fetch_all(&postgres.pool)
    .await
    .expect("notes");
    assert_eq!(
        notes,
        [(
            "ams:32".to_string(),
            1,
            Some("may_be_on_external_holder".to_string())
        ),]
        .into_iter()
        .chain((2..=9).map(|position| ("ams:32".to_string(), position, None)))
        .collect::<Vec<_>>(),
        "an H3C has no external holders, and only its first position has a note"
    );
    positions
        .after_poll(&postgres.pool, printer, &poll(&report("PLA")))
        .await;
    let left: Vec<Option<String>> =
        sqlx::query_scalar("select note from printer_positions where holder = 'ams:0'")
            .fetch_all(&postgres.pool)
            .await
            .expect("left");
    assert!(
        left.iter().all(Option::is_none),
        "an H2D's positions have none"
    );
}

#[path = "positions_tests/changes.rs"]
mod changes;
#[path = "positions_tests/retained_validation.rs"]
mod retained_validation;
