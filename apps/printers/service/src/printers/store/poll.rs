use sea_query::{Expr, ExprTrait, Func, PostgresQueryBuilder, Query, UpdateStatement};
use sea_query_sqlx::SqlxBinder;
use sqlx::{AssertSqlSafe, PgPool};

use super::{Connection, PRINTERS, connection::matches_binding};
use crate::postgres::{is_distinct_from, json};
use crate::printers::errors::DOOR_OPEN;
use crate::printers::status::{PrinterStatus, Readings};

// A printer that does not answer says nothing new: its last job and readings stay, timed by
// when it was last seen. A pause, resume or end first seen after it answers again happened
// at a time Prism3D did not see, so it is not given one.
fn update_job(write: &mut UpdateStatement, status: &PrinterStatus) {
    let state = Expr::val(status.job_state.as_deref());
    let running = state.clone().is_in(["printing", "paused"]);
    let previous_state = Expr::col("job_state");
    let saw_transition = is_distinct_from(Expr::col("status"), "unavailable");
    let known_time =
        Expr::case(saw_transition.clone(), Expr::current_timestamp()).finally(Expr::null());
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
                Expr::current_timestamp(),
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

fn answered(write: &mut UpdateStatement, update: &PrinterStatus) -> sqlx::Result<()> {
    let door = if update.errors.iter().any(|error| error.message == DOOR_OPEN) {
        Func::coalesce([Expr::col("door_opened_at"), Expr::current_timestamp()]).into()
    } else {
        Expr::null()
    };
    write
        .value("job_state", update.job_state.as_deref())
        .value("job_name", update.job_name.as_deref())
        .value("job_progress", update.job_progress)
        .value("print_duration", update.print_duration)
        .value("remaining_seconds", update.remaining_seconds)
        .value("seen_at", Expr::current_timestamp())
        .value(
            "back_at",
            Expr::case(
                Expr::col("status")
                    .eq("unavailable")
                    .and(Expr::col("offline_since").is_not_null()),
                Expr::current_timestamp(),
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

fn unanswered(write: &mut UpdateStatement) {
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
                Func::coalesce([Expr::col("seen_at"), Expr::current_timestamp()]),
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
    pool: &PgPool,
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
    update_job(&mut write, update);
    if update.state != "unavailable" {
        answered(&mut write, update)?;
    } else {
        unanswered(&mut write);
    }
    if let Some(readings) = readings {
        update_readings(&mut write, readings)?;
    }
    let (sql, args) = write.build_sqlx(PostgresQueryBuilder);
    let done = sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(pool)
        .await?;
    Ok(done.rows_affected() > 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::printers::protocol::BambuObservation;
    use crate::printers::protocol::DeveloperMode;
    use crate::printers::store;
    use serde_json::json;
    use uuid::Uuid;

    async fn hardware(pool: &PgPool, id: Uuid) -> Option<Vec<u8>> {
        sqlx::query_scalar("select prusa_hardware from printers where id = $1")
            .bind(id)
            .fetch_one(pool)
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn an_outage_keeps_the_match_but_recovery_requires_fresh_identity() {
        let postgres = test_support::postgres().await;
        let pool = &postgres.pool;
        crate::migrate(pool).await.unwrap();
        let id = Uuid::new_v4();
        sqlx::query("insert into printers (id, name, protocol, address) values ($1, 'XL', 'prusalink', 'http://printer.test')")
            .bind(id).execute(pool).await.unwrap();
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
        let postgres = test_support::postgres().await;
        let pool = &postgres.pool;
        crate::migrate(pool).await.expect("migrate");
        let id = Uuid::new_v4();
        sqlx::query(
            "insert into printers (id, name, protocol, address, access_token)
             values ($1, 'Printer', 'prusalink', 'http://printer.test', 'fake')",
        )
        .bind(id)
        .execute(pool)
        .await
        .unwrap();
        let old = store::connection(pool, id).await.unwrap().unwrap();
        sqlx::query("update printers set connection_revision = $1 where id = $2")
            .bind(Uuid::new_v4())
            .bind(id)
            .execute(pool)
            .await
            .unwrap();
        let mut poll = PrinterStatus::unavailable();
        poll.state = "connected".into();
        poll.readings.as_mut().unwrap().hardware = Some([42; 32]);
        assert!(!record(pool, &old, &poll).await.unwrap());
        assert_eq!(hardware(pool, id).await, None);
    }

    #[tokio::test]
    async fn telemetry_does_not_restore_consent_or_keep_a_mode_from_an_unavailable_connection() {
        let postgres = test_support::postgres().await;
        let pool = &postgres.pool;
        crate::migrate(pool).await.expect("migrate");
        let id = Uuid::new_v4();
        sqlx::query(
            "insert into printers (id, name, protocol, address, bambu_manual)
             values ($1, 'Printer', 'bambu', 'printer.test', true)",
        )
        .bind(id)
        .execute(pool)
        .await
        .expect("printer");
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
        let stored: (String, bool, String, f64) = sqlx::query_as(
            "select developer_mode, bambu_manual, job_state, bed_temp from printers where id = $1",
        )
        .bind(id)
        .fetch_one(pool)
        .await
        .expect("stored poll");
        assert_eq!(
            stored,
            ("unverified".into(), false, "printing".into(), 61.0)
        );
    }
}
