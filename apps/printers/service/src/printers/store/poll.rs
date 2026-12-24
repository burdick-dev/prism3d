use sea_query::{Expr, ExprTrait, Func, Query, UpdateStatement};

use super::{Connection, PRINTERS, connection::matches_binding};
use crate::database::{Pool, now, query_pool};
use crate::postgres::{is_distinct_from, json};
use crate::printers::errors::DOOR_OPEN;
use crate::printers::status::{PrinterStatus, Readings};

// A printer that does not answer says nothing new: its last job and readings stay, timed by
// when it was last seen. A pause, resume or end first seen after it answers again happened
// at a time Prism3D did not see, so it is not given one.
fn update_job(write: &mut UpdateStatement, status: &PrinterStatus, at: &Expr) {
    let state = Expr::val(status.job_state.as_deref());
    let running = state.clone().is_in(["printing", "paused"]);
    let previous_state = Expr::col("job_state");
    let saw_transition = is_distinct_from(Expr::col("status"), "unavailable");
    let known_time = Expr::case(saw_transition.clone(), at.clone()).finally(Expr::null());
    let superseded = Query::select()
        .expr(1)
        .from("jobs")
        .and_where(Expr::col("id").eq(Expr::col((PRINTERS, "preparation_job"))))
        .and_where(Expr::col("printer_job_id").ne(status.job_id.as_deref()))
        .take();
    write
        .value(
            "preparation_job",
            Expr::case(
                Expr::col("preparation_job")
                    .is_not_null()
                    .and(Expr::exists(superseded)),
                Expr::null(),
            )
            .finally(Expr::col("preparation_job")),
        )
        .value(
            "job_ended_at",
            Expr::case(
                state
                    .clone()
                    .is_in(["complete", "cancelled", "error"])
                    .and(previous_state.clone().is_in(["printing", "paused"]))
                    .and(saw_transition),
                at.clone(),
            )
            .case(running.clone(), Expr::null())
            .finally(Expr::col("job_ended_at")),
        )
        .value(
            "plate_cleared",
            Expr::case(running, false).finally(Expr::col("plate_cleared")),
        )
        .value(
            "paused_at",
            Expr::case(
                state.clone().eq("paused").and(
                    is_distinct_from(previous_state.clone(), "paused").or(is_distinct_from(
                        Expr::col("job_name"),
                        status.job_name.as_deref(),
                    )),
                ),
                known_time.clone(),
            )
            .finally(Expr::col("paused_at")),
        )
        .value(
            "resumed_at",
            Expr::case(
                state.eq("printing").and(previous_state.eq("paused")),
                known_time,
            )
            .finally(Expr::col("resumed_at")),
        );
}

fn answered(write: &mut UpdateStatement, update: &PrinterStatus, at: &Expr) -> sqlx::Result<()> {
    let door = if update.errors.iter().any(|error| error.message == DOOR_OPEN) {
        Func::coalesce([Expr::col("door_opened_at"), at.clone()]).into()
    } else {
        Expr::null()
    };
    write
        .value("job_state", update.job_state.as_deref())
        .value("job_name", update.job_name.as_deref())
        .value("job_progress", update.job_progress)
        .value("print_duration", update.print_duration)
        .value("remaining_seconds", update.remaining_seconds)
        .value("seen_at", at.clone())
        .value(
            "back_at",
            Expr::case(
                Expr::col("status")
                    .eq("unavailable")
                    .and(Expr::col("offline_since").is_not_null()),
                at.clone(),
            )
            .finally(Expr::col("back_at")),
        )
        .value(
            "prusa_hardware",
            update
                .readings
                .as_ref()
                .and_then(|r| r.hardware)
                .map(Vec::from),
        )
        .value("errors", json(&update.errors)?)
        .value("door_opened_at", door);
    Ok(())
}

fn unanswered(write: &mut UpdateStatement, at: Expr) {
    write
        .value("developer_mode", "unverified")
        .value(
            "bambu_observation_version",
            Expr::col("bambu_observation_version")
                .add(Expr::case(Expr::col("developer_mode").ne("unverified"), 1).finally(0)),
        )
        .value(
            "offline_since",
            Expr::case(
                is_distinct_from(Expr::col("status"), "unavailable"),
                Func::coalesce([Expr::col("seen_at"), at]),
            )
            .finally(Expr::col("offline_since")),
        );
}

fn update_readings(write: &mut UpdateStatement, readings: &Readings) -> sqlx::Result<()> {
    write
        .value("nozzle_temp", readings.nozzle)
        .value("bed_temp", readings.bed)
        .value("chamber_temp", readings.chamber)
        .value("toolheads", json(&readings.toolheads)?)
        .value("slots", readings.slots.as_ref().map(json).transpose()?)
        .value("light_on", readings.light)
        .value("details", json(readings.card_details())?);
    Ok(())
}

/// Saves one poll. `false` means no printer row matched: the printer was removed, or edited to
/// a new address, key, or serial, so this poll is from a machine it no longer points at.
/// When `readings` is `None` the heaters were not read, and the stored readings stay.
pub(in crate::printers) async fn record(
    pool: &Pool,
    printer: &Connection,
    update: &PrinterStatus,
) -> Result<bool, sqlx::Error> {
    let readings = update
        .readings
        .as_ref()
        .filter(|_| update.state != "unavailable");
    let mut write = Query::update();
    write
        .table(PRINTERS)
        .value("status", update.state.as_str())
        .value(
            "snapmaker_hardware",
            readings.and_then(|r| r.snapmaker_hardware).map(Vec::from),
        )
        .cond_where(matches_binding(printer));
    let at = now(pool.engine());
    update_job(&mut write, update, &at);
    if update.state != "unavailable" {
        answered(&mut write, update, &at)?;
    } else {
        unanswered(&mut write, at);
    }
    if let Some(readings) = readings {
        update_readings(&mut write, readings)?;
    }
    let done = query_pool!(pool, write, query_with, execute)?;
    Ok(done.rows_affected() > 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::printers::protocol::BambuObservation;
    use crate::printers::protocol::DeveloperMode;
    use crate::printers::store;
    use crate::test_database::Database;
    use serde_json::json;
    use uuid::Uuid;

    async fn hardware(pool: &Pool, id: Uuid) -> Option<Vec<u8>> {
        let saved = Query::select()
            .column("prusa_hardware")
            .from(PRINTERS)
            .and_where(Expr::col("id").eq(id))
            .take();
        query_pool!(pool, saved, query_scalar_with, fetch_one).unwrap()
    }

    async fn register(pool: &Pool, protocol: &str, token: Option<&str>, manual: bool) -> Uuid {
        let id = Uuid::new_v4();
        let insert = Query::insert()
            .into_table(PRINTERS)
            .columns([
                "id",
                "name",
                "protocol",
                "address",
                "access_token",
                "bambu_manual",
            ])
            .values_panic([
                Expr::val(id),
                Expr::val("Printer"),
                Expr::val(protocol),
                Expr::val("http://printer.test"),
                Expr::val(token),
                Expr::val(manual),
            ])
            .take();
        query_pool!(pool, insert, query_with, execute).unwrap();
        id
    }

    #[tokio::test]
    async fn an_outage_keeps_the_match_but_recovery_requires_fresh_identity() {
        let db = Database::new().await;
        let pool = &db.pool;
        let id = register(pool, "prusalink", None, false).await;
        let printer = store::connection(pool, id).await.unwrap().unwrap();
        let mut poll = PrinterStatus::unavailable();
        poll.state = "connected".into();
        poll.readings.as_mut().unwrap().hardware = Some([42; 32]);
        assert!(record(pool, &printer, &poll).await.unwrap());
        assert!(
            record(pool, &printer, &PrinterStatus::unavailable())
                .await
                .unwrap()
        );
        // Offline fallback can still identify the last known machine.
        assert_eq!(hardware(pool, id).await, Some(vec![42; 32]));
        // Reachability alone cannot establish that the same printer answered.
        poll.readings.as_mut().unwrap().hardware = None;
        assert!(record(pool, &printer, &poll).await.unwrap());
        assert_eq!(hardware(pool, id).await, None);

        poll.readings.as_mut().unwrap().hardware = Some([43; 32]);
        assert!(record(pool, &printer, &poll).await.unwrap());
        assert_eq!(hardware(pool, id).await, Some(vec![43; 32]));
    }

    #[tokio::test]
    async fn a_retired_poll_cannot_identify_the_new_revision_at_the_same_address() {
        let db = Database::new().await;
        let pool = &db.pool;
        let id = register(pool, "prusalink", Some("fake"), false).await;
        let old = store::connection(pool, id).await.unwrap().unwrap();
        let revise = Query::update()
            .table(PRINTERS)
            .value("connection_revision", Uuid::new_v4())
            .and_where(Expr::col("id").eq(id))
            .take();
        query_pool!(pool, revise, query_with, execute).unwrap();
        let mut poll = PrinterStatus::unavailable();
        poll.state = "connected".into();
        poll.readings.as_mut().unwrap().hardware = Some([42; 32]);
        assert!(!record(pool, &old, &poll).await.unwrap());
        assert_eq!(hardware(pool, id).await, None);
    }

    #[tokio::test]
    async fn telemetry_does_not_restore_consent_or_keep_a_mode_from_an_unavailable_connection() {
        let db = Database::new().await;
        let pool = &db.pool;
        let id = register(pool, "bambu", None, true).await;
        let printer = store::connection(pool, id).await.unwrap().unwrap();
        let status = crate::printers::bambu::parse_report(&json!({
            "print": {"gcode_state": "RUNNING", "bed_temper": 61.0}
        }));

        assert!(
            store::record_mode(
                pool,
                &printer,
                BambuObservation {
                    mode: DeveloperMode::Off,
                    ..BambuObservation::default()
                },
            )
            .await
            .expect("record Off without depending on the observation history")
        );
        assert!(record(pool, &printer, &status).await.unwrap());
        assert!(
            record(pool, &printer, &PrinterStatus::unavailable())
                .await
                .unwrap()
        );
        let saved = Query::select()
            .columns(["developer_mode", "bambu_manual", "job_state", "bed_temp"])
            .from(PRINTERS)
            .and_where(Expr::col("id").eq(id))
            .take();
        let stored: (String, bool, String, f64) =
            query_pool!(pool, saved, query_as_with, fetch_one).expect("stored poll");
        assert_eq!(
            stored,
            ("unverified".into(), false, "printing".into(), 61.0)
        );
    }
}
