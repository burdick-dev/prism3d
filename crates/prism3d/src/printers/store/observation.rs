//! Bambu Developer Mode evidence is written when the live reader accepts it, not on a poll.

use sqlx::PgPool;

use super::Connection;
use crate::printers::protocol::BambuObservation;

/// Accepts an observation only from this connection. A conclusive result cancels manual
/// consent atomically, including if the connection later returns to Unverified.
pub(in crate::printers) async fn record_mode(
    pool: &PgPool,
    printer: &Connection,
    observed: BambuObservation,
) -> sqlx::Result<bool> {
    let done = sqlx::query(
        "update printers
         set developer_mode = $6,
             bambu_manual = bambu_manual AND $6 = 'unverified' AND NOT $7,
             bambu_observation_version = bambu_observation_version +
                 CASE WHEN $6 <> developer_mode OR ($7 AND bambu_manual) THEN 1 ELSE 0 END
         where id = $1 and connection_revision = $2
           and address = $3 and access_token is not distinct from $4 and serial is not distinct from $5",
    )
    .bind(printer.id)
    .bind(printer.revision)
    .bind(&printer.address)
    .bind(&printer.token)
    .bind(&printer.serial)
    .bind(observed.mode.as_str())
    .bind(observed.conclusive_seen)
    .execute(pool)
    .await?;
    Ok(done.rows_affected() > 0)
}

/// A saved diagnosis does not count as a fresh report when the service starts. A revoked
/// consent stays revoked.
pub(in crate::printers) async fn reset_modes(pool: &PgPool) -> sqlx::Result<()> {
    sqlx::query(
        "update printers set developer_mode = 'unverified', preparation_job = null, preparation_result = null,
             bambu_observation_version = bambu_observation_version + 1
         where developer_mode <> 'unverified' or preparation_job is not null",
    )
    .execute(pool)
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::printers::models;
    use crate::printers::protocol::{BambuControls, DeveloperMode, Target};
    use crate::printers::store::{self, Changes};

    #[tokio::test]
    async fn an_unverified_probe_cannot_grant_manual_against_a_live_conclusive_mode() {
        let db = test_support::postgres().await;
        let pool = &db.pool;
        crate::migrate(pool).await.expect("migrate");
        let model = models::find("bambu-x1c").unwrap();
        let target = Target {
            address: "printer.test",
            username: None,
            secret: None,
            serial: None,
        };
        for mode in [DeveloperMode::Off, DeveloperMode::On] {
            let printer = store::NewPrinter {
                name: "Printer",
                location: None,
                camera_rotation: None,
                target,
                model,
            }
            .insert(pool, Some((mode, BambuControls::MonitoringOnly)), None)
            .await
            .unwrap();
            let (id, revision) = (printer.id, printer.revision);
            let manual_edit = Changes {
                name: "Manual",
                location: None,
                model,
                target,
                reconnect: false,
                camera: None,
                camera_rotation: None,
                revision,
                restart_as: None,
                observed_bambu_version: Some(printer.bambu_observation_version),
                developer_mode: Some(DeveloperMode::Unverified),
                bambu_manual: Some(true),
            };
            assert!(!store::update(pool, id, manual_edit).await.unwrap());
            let unchanged = store::printer(pool, id).await.unwrap().unwrap();
            assert_eq!(unchanged.developer_mode.as_deref(), Some(mode.as_str()));
            assert!(!unchanged.bambu_manual);
        }
    }
}
