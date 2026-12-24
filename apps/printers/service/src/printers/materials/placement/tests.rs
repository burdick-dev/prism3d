use std::num::NonZeroU32;

use prism3d_contracts::machines::Position;
use prism3d_contracts::machines::readiness_v1::{PlacementRequirement, bind_filament_placement};

use crate::database::query_pool;
use crate::test_database::Database;

use super::*;

mod authority;
use authority::{Workshop, assert_authority_fenced};
use prism3d_contracts::host::identity_v1::bind_caller_audience;

async fn setup() -> (
    Database,
    Database,
    PlacementPort,
    FilamentPlacementGrant,
    Caller,
    PlacementTarget,
) {
    let (db, host) = tokio::join!(Database::new(), Database::new());
    let machine = Uuid::new_v4();
    let insert = Query::insert()
        .into_table("printers")
        .columns(["id", "name", "status"])
        .values_panic([Expr::val(machine), Expr::val("Test"), Expr::val("ready")])
        .take();
    query_pool!(&db.pool, insert, query_with, execute).unwrap();
    let (workshop, caller) = Workshop::new(host.pool.clone(), machine).await;
    let (grant, access) = bind_filament_placement();
    let port = PlacementPort::new(db.pool.clone(), Arc::new(workshop), access);
    let target = PlacementTarget {
        machine: machine.into(),
        position: Position {
            holder: FALLBACK.try_into().unwrap(),
            unit_serial: None,
            slot: NonZeroU32::MIN,
        },
    };
    (db, host, port, grant, caller, target)
}

async fn first_report(db: &mut Transaction<'_>, target: &PlacementTarget) -> sqlx::Result<()> {
    let first = Query::insert()
        .into_table("printer_positions")
        .columns([
            "printer_id",
            "holder",
            "label",
            "position",
            "loaded",
            "tag_kind",
            "tag",
        ])
        .values_panic([
            Expr::val(Uuid::from(target.machine)),
            Expr::val("external"),
            Expr::val("External"),
            Expr::val(1),
            Expr::val(true),
            Expr::val("rfid"),
            Expr::val("original"),
        ])
        .take();
    query_tx!(db, first, query_with, execute).map(drop)
}

async fn report(pool: &Pool, target: &PlacementTarget) {
    let mut tx = pool.begin().await.unwrap();
    first_report(&mut tx, target).await.unwrap();
    tx.commit().await.unwrap();
}

async fn assert_sqlite_busy(pool: &Pool) {
    let Err(error) = pool.begin_nowait().await else {
        panic!("another writer got the SQLite owner reservation");
    };
    assert_eq!(
        error.as_database_error().unwrap().code().as_deref(),
        Some("5")
    );
}

async fn assert_report_fenced(pool: &Pool, target: &PlacementTarget) {
    match pool {
        Pool::Postgres(_) => {
            let mut report = pool.begin().await.unwrap();
            let Transaction::Postgres(pg) = &mut report else {
                unreachable!()
            };
            sqlx::query("set local lock_timeout = '50ms'")
                .execute(&mut **pg)
                .await
                .unwrap();
            let blocked = first_report(&mut report, target).await.unwrap_err();
            assert_eq!(
                blocked.as_database_error().unwrap().code().as_deref(),
                Some("55P03")
            );
            report.rollback().await.unwrap();
        }
        Pool::Sqlite(_) => assert_sqlite_busy(pool).await,
    }
}

#[tokio::test]
async fn a_manual_fallback_holds_first_report_and_both_grants_until_local_rollback() {
    let (db, host, reader, grant, caller, target) = setup().await;
    let review = reader
        .current_placement(&grant, &caller, &target)
        .await
        .unwrap();
    assert_eq!(review.snapshot().state, PlacementState::ManualExternal);
    let check = || PlacementCheck {
        destination: &target,
        reviewed: &review,
        requirement: PlacementRequirement::UnreportedExternal,
    };
    let fence = reader
        .hold_placement(&grant, &caller, check())
        .await
        .unwrap();
    assert_authority_fenced(&host.pool).await;
    assert_report_fenced(&db.pool, &target).await;

    let inventory = Database::new().await;
    let mut local = inventory.pool.begin().await.unwrap();
    let change = Query::insert()
        .into_table("printers")
        .columns(["id", "name"])
        .values_panic([Expr::val(Uuid::nil()), Expr::val("Would have been added")])
        .take();
    query_tx!(&mut local, change, query_with, execute).unwrap();
    fence.check_deadline(Instant::now()).unwrap();
    local.rollback().await.unwrap();
    let present: i64 = query_pool!(
        &inventory.pool,
        Query::select()
            .expr(Expr::col(sea_query::Asterisk).count())
            .from("printers"),
        query_scalar_with,
        fetch_one
    )
    .unwrap();
    assert_eq!(present, 0);
    assert_report_fenced(&db.pool, &target).await;
    drop(fence);
    report(&db.pool, &target).await;
    assert!(matches!(
        reader.hold_placement(&grant, &caller, check()).await,
        Err(PlacementError::Changed)
    ));
}

#[tokio::test]
async fn percent_does_not_invalidate_a_review_but_switching_away_and_back_does() {
    let (db, _host, reader, grant, caller, target) = setup().await;
    report(&db.pool, &target).await;
    let review = reader
        .current_placement(&grant, &caller, &target)
        .await
        .unwrap();
    let tag = ReportedTag {
        kind: "rfid".into(),
        value: "ORIGINAL".into(),
    };
    let check = || PlacementCheck {
        destination: &target,
        reviewed: &review,
        requirement: PlacementRequirement::ReportedTag(&tag),
    };
    let progress = Query::update()
        .table("printer_positions")
        .value("remaining", 75.0)
        .take();
    query_pool!(&db.pool, progress, query_with, execute).unwrap();
    let hold = reader
        .hold_placement(&grant, &caller, check())
        .await
        .unwrap();
    drop(hold);
    for tag in ["second", "original"] {
        let change = Query::update()
            .table("printer_positions")
            .value("tag", tag)
            .take();
        query_pool!(&db.pool, change, query_with, execute).unwrap();
    }
    assert!(matches!(
        reader.hold_placement(&grant, &caller, check()).await,
        Err(PlacementError::Changed)
    ));
}

#[tokio::test]
async fn foreign_grants_callers_and_revoked_writes_cannot_get_a_placement_hold() {
    let (_db, host, reader, grant, caller, target) = setup().await;
    let (foreign, _) = bind_filament_placement();
    let (issuer, _) = bind_caller_audience();
    for (grant, caller) in [(&foreign, &caller), (&grant, &issuer.issue(Uuid::new_v4()))] {
        assert!(matches!(
            reader.current_placement(grant, caller, &target).await,
            Err(PlacementError::Forbidden)
        ));
    }
    let review = reader
        .current_placement(&grant, &caller, &target)
        .await
        .unwrap();
    let revoke = Query::update()
        .table("fixture_grants")
        .value("enabled", false)
        .and_where(Expr::col("action").eq("assign"))
        .take();
    query_pool!(&host.pool, revoke, query_with, execute).unwrap();
    assert!(matches!(
        reader
            .hold_placement(
                &grant,
                &caller,
                PlacementCheck {
                    destination: &target,
                    reviewed: &review,
                    requirement: PlacementRequirement::Unchanged,
                }
            )
            .await,
        Err(PlacementError::Forbidden)
    ));
}

#[tokio::test]
async fn ams_review_distinguishes_missing_ambiguous_and_unreported_positions() {
    let (db, _host, reader, grant, caller, mut target) = setup().await;
    target.position.holder = "ams:0".try_into().unwrap();
    target.position.unit_serial = Some("serial".try_into().unwrap());
    assert!(matches!(
        reader.current_placement(&grant, &caller, &target).await,
        Err(PlacementError::TargetMissing)
    ));
    let add = Query::insert()
        .into_table("printer_positions")
        .columns(["printer_id", "holder", "unit_id", "unit_serial", "position"])
        .values_panic([
            Expr::val(Uuid::from(target.machine)),
            Expr::val("ams:0"),
            Expr::val(0),
            Expr::val("serial"),
            Expr::val(1),
        ])
        .take();
    query_pool!(&db.pool, add, query_with, execute).unwrap();
    let empty = reader
        .current_placement(&grant, &caller, &target)
        .await
        .unwrap();
    assert_eq!(
        empty.snapshot().state,
        PlacementState::AttachedAms(PlacementReport::Empty)
    );

    let unreported = Query::update()
        .table("printer_positions")
        .value("unreported", true)
        .take();
    query_pool!(&db.pool, unreported, query_with, execute).unwrap();
    let unreported = reader
        .current_placement(&grant, &caller, &target)
        .await
        .unwrap();
    assert_eq!(
        unreported.snapshot().state,
        PlacementState::AttachedAms(PlacementReport::Unreported)
    );
    let ambiguous = Query::update()
        .table("printer_positions")
        .value("ambiguous_holder", true)
        .take();
    query_pool!(&db.pool, ambiguous, query_with, execute).unwrap();
    assert!(matches!(
        reader.current_placement(&grant, &caller, &target).await,
        Err(PlacementError::Unavailable)
    ));
    let replacement = Query::update()
        .table("printer_positions")
        .value("ambiguous_holder", false)
        .value("unit_serial", "replacement")
        .take();
    query_pool!(&db.pool, replacement, query_with, execute).unwrap();
    assert!(matches!(
        reader
            .hold_placement(
                &grant,
                &caller,
                PlacementCheck {
                    destination: &target,
                    reviewed: &unreported,
                    requirement: PlacementRequirement::Unchanged,
                }
            )
            .await,
        Err(PlacementError::Changed)
    ));
}

#[tokio::test]
async fn owner_outage_is_not_a_missing_machine_and_a_pending_writer_refuses_a_hold() {
    let (db, _host, reader, grant, caller, target) = setup().await;
    let review = reader
        .current_placement(&grant, &caller, &target)
        .await
        .unwrap();
    let mut writer = db.pool.begin().await.unwrap();
    first_report(&mut writer, &target).await.unwrap();
    assert!(matches!(
        reader
            .hold_placement(
                &grant,
                &caller,
                PlacementCheck {
                    destination: &target,
                    reviewed: &review,
                    requirement: PlacementRequirement::Unchanged,
                }
            )
            .await,
        Err(PlacementError::Unavailable)
    ));
    writer.rollback().await.unwrap();
    query_pool!(
        &db.pool,
        Query::delete().from_table("printers"),
        query_with,
        execute
    )
    .unwrap();
    assert!(matches!(
        reader.current_placement(&grant, &caller, &target).await,
        Err(PlacementError::TargetMissing)
    ));
    db.pool.close().await;
    assert!(matches!(
        reader.current_placement(&grant, &caller, &target).await,
        Err(PlacementError::Unavailable)
    ));
}

#[tokio::test]
async fn an_out_of_range_slot_is_missing_not_a_wrapped_position_or_a_store_failure() {
    let (_db, _host, reader, grant, caller, mut target) = setup().await;
    target.position.slot = NonZeroU32::MAX;
    assert!(matches!(
        reader.current_placement(&grant, &caller, &target).await,
        Err(PlacementError::TargetMissing)
    ));
}
