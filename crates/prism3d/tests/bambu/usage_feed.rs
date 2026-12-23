//! Run both owners against separate databases with normal Bambu observation
//! ingress. A restarted Filament reader gets only the changes after its
//! durable checkpoint, not a current-slot guess or a replayed command.

use std::sync::Arc;
use std::time::Duration;

use filament_service::machines::Machines;
use printer_service::{MaterialsPort, PlacementPort, UsageFeed};
use prism3d_contracts::machines::materials_v1::bind_filament_materials;
use prism3d_contracts::machines::readiness_v1::bind_filament_placement;
use prism3d_contracts::machines::usage_v1::{
    FilamentUsageGrant, UsageReader, UsageRevision, bind_filament_usage,
};
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

use super::{App, Printer, TestResult, broker, common, draft, post};

const TAG: &str = "A1B2C3D4E5F60718293A4B5C6D7E8F90";
const AMS: &str = "19C06A510600123";

async fn printer_report(printer: &Printer, job: &str, state: &str, remaining: i32) {
    printer
        .set_print([
            ("gcode_state", json!(state)),
            ("subtask_id", json!(job)),
            (
                "ams",
                json!({"ams": [{"id": "0", "sn": AMS, "info": "1001", "tray": [
                    {"id": "0", "tray_type": "PLA", "tray_color": "FF8800FF",
                     "remain": remaining, "tray_info_idx": "GFA00", "tray_uuid": TAG}
                ]}]}),
            ),
        ])
        .await;
}

fn consumer(app: &App, machines_pool: &PgPool) -> Machines {
    let (materials_grant, materials_access) = bind_filament_materials();
    let (usage_grant, usage_access) = bind_filament_usage();
    let (placement_grant, placement_access) = bind_filament_placement();
    Machines::new(
        Arc::new(MaterialsPort::new(machines_pool.clone(), materials_access)),
        materials_grant,
        Arc::new(UsageFeed::new(machines_pool.clone(), usage_access)),
        usage_grant,
        Arc::new(PlacementPort::new(
            machines_pool.clone(),
            app.state.identity.clone(),
            placement_access,
        )),
        placement_grant,
    )
}

async fn spool(pool: &PgPool) -> Uuid {
    let (spool, tag) = (Uuid::new_v4(), Uuid::new_v4());
    sqlx::query(
        "insert into spools (id, bought_as, starting_weight_grams, remaining_weight_grams)
         values ($1, 'refill', 1000, 800)",
    )
    .bind(spool)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "insert into spool_tags (id, spool_id, kind, value) values ($1, $2, 'bambu_rfid', $3)",
    )
    .bind(tag)
    .bind(spool)
    .bind(TAG)
    .execute(pool)
    .await
    .unwrap();
    spool
}

async fn remaining(pool: &PgPool, spool: Uuid) -> f64 {
    sqlx::query_scalar("select remaining_weight_grams::float8 from spools where id = $1")
        .bind(spool)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn wait_until(mut ready: impl AsyncFnMut() -> bool) {
    tokio::time::timeout(Duration::from_secs(15), async {
        while !ready().await {
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("the owner never committed the expected observation");
}

async fn wait_usage(
    reader: &UsageFeed,
    grant: &FilamentUsageGrant,
    ready: impl Fn(&UsageRevision) -> bool,
) {
    wait_until(async || {
        reader
            .read_changes(grant, None)
            .await
            .unwrap()
            .changes()
            .iter()
            .any(|change| ready(&change.usage))
    })
    .await;
}

async fn wait_started(pool: &PgPool, native_id: &str) {
    wait_until(async || {
        sqlx::query_scalar("select exists (select from jobs where printer_job_id = $1)")
            .bind(native_id)
            .fetch_one(pool)
            .await
            .unwrap()
    })
    .await;
}

#[tokio::test]
async fn usage_catches_up_on_a_separate_filament_database_after_consumer_restart() -> TestResult {
    use prism3d_contracts::machines::usage_v1::UsageOutcome;

    let db = common::database().await;
    let filament = test_support::postgres().await;
    filament_service::migrate(&filament.pool).await?;
    let stock = spool(&filament.pool).await;
    let has_machines_tables: bool = sqlx::query_scalar(
        "select to_regclass('jobs') is not null or to_regclass('printer_positions') is not null",
    )
    .fetch_one(&filament.pool)
    .await?;
    assert!(
        !has_machines_tables,
        "Filament must not import Machines tables to catch up"
    );

    let printer = Printer::printing(true);
    printer_report(&printer, "577", "RUNNING", 80).await;
    let address = broker(&printer);
    let app = common::serve_with(&db.pool, common::Options::default()).await;
    assert_eq!(post(&app, "", draft(&address)).await?.status(), 201);
    wait_started(&db.pool, "577").await;

    let (observer_grant, access) = bind_filament_usage();
    let observer = UsageFeed::new(db.pool.clone(), access);
    printer_report(&printer, "577", "RUNNING", 76).await;
    wait_usage(&observer, &observer_grant, |usage| {
        usage.percentages.is_some()
    })
    .await;
    let connected = consumer(&app, &db.pool);
    connected.catch_up(&filament.pool).await?;
    assert_eq!(remaining(&filament.pool, stock).await, 760.0);
    drop(connected);

    printer_report(&printer, "577", "FINISH", 74).await;
    wait_usage(&observer, &observer_grant, |usage| {
        usage.outcome == UsageOutcome::Finished
    })
    .await;
    assert_eq!(
        remaining(&filament.pool, stock).await,
        760.0,
        "the owner was not reading"
    );

    let restarted = consumer(&app, &db.pool);
    restarted.catch_up(&filament.pool).await?;
    assert_eq!(remaining(&filament.pool, stock).await, 740.0);
    restarted.catch_up(&filament.pool).await?;
    assert_eq!(
        remaining(&filament.pool, stock).await,
        740.0,
        "redelivery must not deduct twice"
    );

    // The next job reuses the same occupant observation, not a newly
    // fabricated occupancy event whose timestamp equals this job's start.
    printer_report(&printer, "578", "RUNNING", 74).await;
    wait_started(&db.pool, "578").await;
    printer_report(&printer, "578", "FINISH", 73).await;
    wait_usage(&observer, &observer_grant, |usage| {
        usage.outcome == UsageOutcome::Finished
            && usage
                .percentages
                .is_some_and(|value| f64::from(value.at_start) == 74.0)
    })
    .await;
    restarted.catch_up(&filament.pool).await?;
    assert_eq!(remaining(&filament.pool, stock).await, 730.0);
    assert!(
        printer.sent().await.is_empty(),
        "recovery must not send equipment commands"
    );
    Ok(())
}
