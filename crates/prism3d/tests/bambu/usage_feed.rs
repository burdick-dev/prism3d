//! Run both owners against separate databases with normal Bambu observation
//! ingress. A restarted Filament reader gets only the changes after its
//! durable checkpoint, not a current-slot guess or a replayed command.
//! Keep the Filament peer on PostgreSQL while the Machines backend changes.

use std::sync::Arc;
use std::time::Duration;

use filament_service::machines::Machines;
use printer_service::database::Pool;
use printer_service::{MaterialsPort, PlacementPort, UsageFeed};
use prism3d_contracts::machines::materials_v1::bind_filament_materials;
use prism3d_contracts::machines::readiness_v1::bind_filament_placement;
use prism3d_contracts::machines::usage_v1::{
    FilamentUsageGrant, UsageReader, UsageRevision, bind_filament_usage,
};
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

use super::{App, CODE, Printer, SERIAL, TestResult, common, draft, mqtt, post};

const TAG: &str = "A1B2C3D4E5F60718293A4B5C6D7E8F90";
const AMS: &str = "19C06A510600123";

fn fields(job: &str, state: &str, remaining: i32) -> serde_json::Map<String, serde_json::Value> {
    json!({
        "gcode_state": state,
        "subtask_id": job,
        "ams": {"ams": [{"id": "0", "sn": AMS, "info": "1001", "tray": [
            {"id": "0", "tray_type": "PLA", "tray_color": "FF8800FF",
             "remain": remaining, "tray_info_idx": "GFA00", "tray_uuid": TAG}
        ]}]}
    })
    .as_object()
    .unwrap()
    .clone()
}

async fn publish(
    printer: &Printer,
    push: &mut impl FnMut(Report) -> ReportResult,
    job: &str,
    state: &str,
    remaining: i32,
) -> TestResult {
    let fields = fields(job, state, remaining);
    // Bambu normally pushes deltas to an already-open link. Keep its reply
    // to a subsequent full request consistent with the newer report too.
    printer.print.lock().await.extend(fields.clone());
    push(json!({"print": fields}))?;
    Ok(())
}

fn consumer(app: &App, machines_pool: &Pool) -> Machines {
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
            prism3d::printer_authority(app.state.identity.clone()),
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

async fn wait_until(expected: &str, mut ready: impl AsyncFnMut() -> bool) {
    tokio::time::timeout(Duration::from_secs(15), async {
        while !ready().await {
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("the owner never committed {expected}"));
}

async fn wait_usage(
    reader: &UsageFeed,
    grant: &FilamentUsageGrant,
    expected: &str,
    ready: impl Fn(&UsageRevision) -> bool,
) -> UsageRevision {
    let mut found = None;
    wait_until(expected, async || {
        found = reader
            .read_changes(grant, None)
            .await
            .unwrap()
            .changes()
            .iter()
            .find(|change| ready(&change.usage))
            .map(|change| change.usage.clone());
        found.is_some()
    })
    .await;
    found.unwrap()
}

async fn wait_started(pool: &Pool, native_id: &str) {
    wait_until(&format!("opening job {native_id}"), async || {
        crate::machines_sql!(
            pool,
            sqlx::query_scalar("select exists (select 1 from jobs where printer_job_id = $1)")
                .bind(native_id),
            fetch_one
        )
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
    assert_no_machines_tables(&filament.pool).await?;
    let owner = filament_service::Database::from(filament.pool.clone());

    let (printer, app, mut push) = start_printing(&db).await?;

    let (observer_grant, access) = bind_filament_usage();
    let observer = UsageFeed::new(db.pool.clone(), access);
    publish(&printer, &mut push, "577", "RUNNING", 76).await?;
    let first_usage = wait_usage(
        &observer,
        &observer_grant,
        "the first percentage drop",
        |usage| usage.percentages.is_some(),
    )
    .await;
    let connected = consumer(&app, &db.pool);
    connected.catch_up(&owner).await?;
    assert_eq!(remaining(&filament.pool, stock).await, 760.0);
    drop(connected);

    publish(&printer, &mut push, "577", "FINISH", 74).await?;
    wait_usage(
        &observer,
        &observer_grant,
        "completion of the first job",
        |usage| usage.outcome == UsageOutcome::Finished,
    )
    .await;
    assert_eq!(
        remaining(&filament.pool, stock).await,
        760.0,
        "the owner was not reading"
    );

    let restarted = consumer(&app, &db.pool);
    restarted.catch_up(&owner).await?;
    assert_eq!(remaining(&filament.pool, stock).await, 740.0);
    restarted.catch_up(&owner).await?;
    assert_eq!(
        remaining(&filament.pool, stock).await,
        740.0,
        "redelivery must not deduct twice"
    );

    // The next job reuses the same occupant observation, not a newly
    // fabricated occupancy event whose timestamp equals this job's start.
    publish(&printer, &mut push, "578", "RUNNING", 74).await?;
    wait_started(&db.pool, "578").await;
    publish(&printer, &mut push, "578", "FINISH", 73).await?;
    let repeat_usage = wait_usage(
        &observer,
        &observer_grant,
        "completion of the repeat job",
        |usage| {
            usage.outcome == UsageOutcome::Finished
                && usage
                    .percentages
                    .is_some_and(|value| f64::from(value.at_start) == 74.0)
        },
    )
    .await;
    assert_ne!(first_usage.job_id, repeat_usage.job_id);
    let occupied_at = first_usage
        .occupancy_observed_at
        .expect("committed opening observation");
    assert_eq!(repeat_usage.occupancy_observed_at, Some(occupied_at));
    restarted.catch_up(&owner).await?;
    assert_eq!(remaining(&filament.pool, stock).await, 730.0);
    assert!(
        printer.sent().await.is_empty(),
        "recovery must not send equipment commands"
    );
    Ok(())
}

async fn assert_no_machines_tables(pool: &PgPool) -> TestResult {
    let present: bool = sqlx::query_scalar(
        "select to_regclass('jobs') is not null or to_regclass('printer_positions') is not null",
    )
    .fetch_one(pool)
    .await?;
    assert!(
        !present,
        "Filament must not import Machines tables to catch up"
    );
    Ok(())
}

type Report = serde_json::Value;
type ReportResult = Result<(), Box<rumqttd::local::LinkError>>;

async fn start_printing(
    db: &common::Database,
) -> Result<(Printer, App, impl FnMut(Report) -> ReportResult), Box<dyn std::error::Error>> {
    let printer = Printer::printing(true);
    printer
        .print
        .lock()
        .await
        .extend(fields("577", "RUNNING", 80));
    let fake = printer.clone();
    let (address, push) =
        mqtt::reporting_broker(SERIAL, CODE, move |request| fake.answer(request))?;
    let app = common::serve(db).await;
    assert_eq!(post(&app, "", draft(&address)).await?.status(), 201);
    wait_started(&db.pool, "577").await;
    Ok((printer, app, push))
}
