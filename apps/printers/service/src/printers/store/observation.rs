//! Bambu Developer Mode evidence is written when the live reader accepts it, not on a poll.

use sea_query::{Expr, ExprTrait, PostgresQueryBuilder, Query};
use sea_query_sqlx::SqlxBinder;
use sqlx::{AssertSqlSafe, PgPool};

use super::{Connection, PRINTERS, connection::matches_binding};
use crate::printers::protocol::BambuObservation;

/// Accepts an observation only from this connection. A conclusive result cancels manual
/// consent atomically, including if the connection later returns to Unverified.
pub(in crate::printers) async fn record_mode(
    pool: &PgPool,
    printer: &Connection,
    observed: BambuObservation,
) -> sqlx::Result<bool> {
    let mode = observed.mode.as_str();
    let manual = Expr::col("bambu_manual");
    let conclusive = Expr::val(observed.conclusive_seen);
    let new_evidence = Expr::col("developer_mode")
        .ne(mode)
        .or(conclusive.clone().and(manual.clone()));
    let (sql, args) = Query::update()
        .table(PRINTERS)
        .value("developer_mode", mode)
        .value(
            "bambu_manual",
            manual.and(mode == "unverified").and(conclusive.not()),
        )
        .value(
            "bambu_observation_version",
            Expr::col("bambu_observation_version").add(Expr::case(new_evidence, 1).finally(0)),
        )
        .cond_where(matches_binding(printer))
        .build_sqlx(PostgresQueryBuilder);
    let done = sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(pool)
        .await?;
    Ok(done.rows_affected() > 0)
}

/// A saved diagnosis does not count as a fresh report when the service starts. A revoked
/// consent stays revoked.
pub(in crate::printers) async fn reset_modes(pool: &PgPool) -> sqlx::Result<()> {
    let (sql, args) = Query::update()
        .table(PRINTERS)
        .value("developer_mode", "unverified")
        .value("preparation_job", Expr::null())
        .value("preparation_result", Expr::null())
        .value(
            "bambu_observation_version",
            Expr::col("bambu_observation_version").add(1),
        )
        .and_where(
            Expr::col("developer_mode")
                .ne("unverified")
                .or(Expr::col("preparation_job").is_not_null()),
        )
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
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
