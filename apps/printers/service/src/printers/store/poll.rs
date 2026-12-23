use sqlx::PgPool;
use sqlx::types::Json;

use super::Connection;
use crate::printers::errors::DOOR_OPEN;
use crate::printers::status::PrinterStatus;

// A printer that does not answer says nothing new: its last job and readings stay, timed by
// when it was last seen. A pause, resume or end first seen after it answers again happened
// at a time Prism3D did not see, so it is not given one.
const RECORD: &str = "update printers
         set status = $2,
             job_state = CASE WHEN $19 THEN $3 ELSE job_state END,
             job_name = CASE WHEN $19 THEN $4 ELSE job_name END,
             preparation_job = case when preparation_job is not null and exists (
                 select from jobs where id=preparation_job and printer_job_id <> $25
             ) then null else preparation_job end,
             job_progress = CASE WHEN $19 THEN $5 ELSE job_progress END,
             print_duration = CASE WHEN $19 THEN $9 ELSE print_duration END,
             remaining_seconds = CASE WHEN $19 THEN $14 ELSE remaining_seconds END,
             job_ended_at = CASE
                 WHEN $3 IN ('complete', 'cancelled', 'error')
                     AND job_state IN ('printing', 'paused') AND status IS DISTINCT FROM 'unavailable'
                     THEN now()
                 WHEN $3 IN ('printing', 'paused') THEN NULL
                 ELSE job_ended_at END,
             plate_cleared = CASE WHEN $3 IN ('printing', 'paused') THEN false ELSE plate_cleared END,
             seen_at = CASE WHEN $19 THEN now() ELSE seen_at END,
             offline_since = CASE
                 WHEN NOT $19 AND status IS DISTINCT FROM 'unavailable' THEN coalesce(seen_at, now())
                 ELSE offline_since END,
             back_at = CASE
                 WHEN $19 AND status = 'unavailable' AND offline_since IS NOT NULL THEN now()
                 ELSE back_at END,
             paused_at = CASE
                 WHEN $3 = 'paused' AND (job_state IS DISTINCT FROM 'paused' OR job_name IS DISTINCT FROM $4) THEN
                     CASE WHEN status IS DISTINCT FROM 'unavailable' THEN now() END
                 ELSE paused_at END,
             resumed_at = CASE
                 WHEN $3 = 'printing' AND job_state = 'paused' THEN
                     CASE WHEN status IS DISTINCT FROM 'unavailable' THEN now() END
                 ELSE resumed_at END,
             nozzle_temp = CASE WHEN $6 THEN $7 ELSE nozzle_temp END,
             bed_temp = CASE WHEN $6 THEN $8 ELSE bed_temp END,
             chamber_temp = CASE WHEN $6 THEN $10 ELSE chamber_temp END,
             toolheads = CASE WHEN $6 THEN $11 ELSE toolheads END,
             slots = CASE WHEN $6 THEN $12 ELSE slots END,
             light_on = CASE WHEN $6 THEN $13 ELSE light_on END,
             details = CASE WHEN $6 THEN $15 ELSE details END,
             prusa_hardware = CASE WHEN $19 THEN $23 ELSE prusa_hardware END,
             snapmaker_hardware = $24,
             errors = CASE WHEN $19 THEN $20 ELSE errors END,
             door_opened_at = CASE WHEN NOT $19 THEN door_opened_at WHEN $21 THEN coalesce(door_opened_at, now()) END,
             developer_mode = CASE WHEN NOT $19 THEN 'unverified' ELSE developer_mode END,
             bambu_observation_version = bambu_observation_version +
                 CASE WHEN NOT $19 AND developer_mode <> 'unverified' THEN 1 ELSE 0 END
         where id = $1 and address = $16 and access_token is not distinct from $17
           and serial is not distinct from $18 and connection_revision = $22";

/// Saves one poll. `false` means no printer row matched: the printer was removed, or edited to
/// a new address, key, or serial, so this poll is from a machine it no longer points at.
/// When `readings` is `None` the heaters were not read, and the stored readings stay.
pub(in crate::printers) async fn record(
    pool: &PgPool,
    printer: &Connection,
    update: &PrinterStatus,
) -> Result<bool, sqlx::Error> {
    let answered = update.state != "unavailable";
    let readings = update.readings.as_ref().filter(|_| answered);
    let done = sqlx::query(RECORD)
        .bind(printer.id)
        .bind(&update.state)
        .bind(&update.job_state)
        .bind(&update.job_name)
        .bind(update.job_progress)
        .bind(readings.is_some())
        .bind(readings.and_then(|readings| readings.nozzle))
        .bind(readings.and_then(|readings| readings.bed))
        .bind(update.print_duration)
        .bind(readings.and_then(|readings| readings.chamber))
        .bind(readings.map(|readings| Json(readings.toolheads.clone())))
        .bind(readings.and_then(|readings| readings.slots.clone().map(Json)))
        .bind(readings.and_then(|readings| readings.light))
        .bind(update.remaining_seconds)
        .bind(readings.map(|readings| Json(readings.card_details())))
        .bind(&printer.address)
        .bind(&printer.token)
        .bind(&printer.serial)
        .bind(answered)
        .bind(Json(&update.errors))
        .bind(update.errors.iter().any(|error| error.message == DOOR_OPEN))
        .bind(printer.revision)
        .bind(readings.and_then(|r| r.hardware))
        .bind(readings.and_then(|r| r.snapmaker_hardware))
        .bind(&update.job_id)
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
