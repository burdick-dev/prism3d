use std::{num::NonZeroU64, sync::Arc};

use chrono::{DateTime, Utc};
use filament_service::{
    Database,
    inventory::{ChangesReader, InventoryChange, Owner, fence_divergent_restore},
    machines::CatchUpError,
};
use prism3d_contracts::{
    filament::{
        drying_v1::{DryingReader, DryingResultId, DryingSubject, ParticipationEnd, ReviewReason},
        ledger_v1::{
            CarryUsage, LedgerAction, LedgerCommand, LedgerError, Mapping, ReplaceSpool, UsageKey,
            UsageLedger,
        },
        stock_v1::{Mass, SlotStockReader},
    },
    machines::{
        materials_v1::{self as materials, AmsDryingInterval, DryingState, MaterialFact},
        usage_v1 as usage,
    },
};
use uuid::Uuid;

#[path = "../support/database.rs"]
pub mod database;
mod drying;
mod ledger_failures;
mod placement;
mod source;
mod stock;
mod usage_rules;

use source::{Fixture, Subject, at};

#[tokio::test]
async fn corrections_follow_replacement_and_stale_and_duplicate_delivery_do_not_charge_again() {
    let fixture = Fixture::new().await;
    let database = &fixture.db.pool;
    let subject = Subject::new();
    let before = spool(database, 1000).await;
    let replacement = spool(database, 500).await;
    known_tag(database, before, at(1)).await;
    fixture.source.occupancy(subject.occupied(at(2)));
    let initial = subject.print(1, at(2), 76.0);
    fixture.source.usage(initial.clone());
    fixture.receiver().catch_up(database).await.unwrap();
    assert_eq!(weight(database, before).await, Some(960_000));

    let owner = fixture.owner(None);
    let caller = fixture.caller();
    let command = LedgerCommand {
        id: Uuid::new_v4().into(),
        action: LedgerAction::Replace(ReplaceSpool {
            from: before.into(),
            replacement: replacement.into(),
            carry_usage: CarryUsage::Carry,
        }),
    };
    let receipt = owner.apply(&caller, command).await.unwrap();
    let restarted = fixture.owner(None);
    assert_eq!(restarted.apply(&caller, command).await, Ok(receipt));
    assert_eq!(weight(database, before).await, None);
    assert_eq!(weight(database, replacement).await, Some(460_000));

    let correction = subject.print(2, at(2), 74.0);
    fixture.source.usage(correction.clone());
    fixture.source.usage(initial);
    fixture.source.usage(correction);
    fixture.receiver().catch_up(database).await.unwrap();
    assert_eq!(weight(database, replacement).await, Some(440_000));
    let charge = charge(&owner, &caller, fixture.key(&subject)).await;
    assert_eq!(charge.spool(), replacement.into());
    assert_eq!(
        charge.original_net_milligrams(),
        NonZeroU64::new(1_000_000).unwrap()
    );
    assert_eq!(charge.reported(), Some(Mass(60_000)));

    fixture.source.usage(subject.print(3, at(2), 79.0));
    fixture.receiver().catch_up(database).await.unwrap();
    assert_eq!(weight(database, replacement).await, Some(490_000));
    fence_divergent_restore(database).await.unwrap();
    assert!(matches!(
        fixture.receiver().catch_up(database).await,
        Err(CatchUpError::HistoryUnverifiable)
    ));
    assert_eq!(
        restarted.apply(&caller, command).await,
        Err(LedgerError::HistoryUnverifiable)
    );
}

#[tokio::test]
async fn late_occupancy_recovers_without_a_notice_and_ambiguous_history_does_not_charge() {
    let fixture = Fixture::new().await;
    let database = &fixture.db.pool;
    let subject = Subject::new();
    let stock = spool(database, 1000).await;
    known_tag(database, stock, at(1)).await;
    fixture.source.usage(subject.print(1, at(2), 76.0));
    let receiver = Arc::new(fixture.receiver());
    receiver.catch_up(database).await.unwrap();
    assert_eq!(weight(database, stock).await, Some(1_000_000));
    fixture.source.occupancy(subject.occupied(at(2)));
    fixture.source.down(true);
    assert!(matches!(
        receiver.catch_up(database).await,
        Err(CatchUpError::Materials(materials::ReadError::Unavailable))
    ));
    let target = subject.target();
    let owner = fixture.owner(Some(receiver));
    assert_eq!(
        owner.resolve_slot(&fixture.caller(), &target).await,
        Err(prism3d_contracts::filament::stock_v1::StockReadError::Unavailable)
    );

    fixture.source.down(false);
    fixture.receiver().catch_up(database).await.unwrap();
    assert_eq!(weight(database, stock).await, Some(960_000));
    // Another Machines fact appears for the same position and observation time.
    // A later print cannot pick one of the two using feed or UUID order.
    fixture.source.occupancy(subject.occupied(at(3)));
    fixture.source.occupancy(subject.occupied(at(3)));
    let mut new = subject.print(1, at(3), 70.0);
    new.fact_id = Uuid::new_v4().into();
    new.job_id = Uuid::new_v4().into();
    let key = UsageKey {
        source: fixture.source.usage_id(),
        fact: new.fact_id,
    };
    fixture.source.usage(new);
    fixture.receiver().catch_up(database).await.unwrap();
    let attribution = owner
        .attribution(&fixture.caller(), key)
        .await
        .unwrap()
        .unwrap();
    assert!(matches!(
        attribution.mapping,
        Mapping::Unassigned(prism3d_contracts::filament::ledger_v1::Unassigned::AmbiguousOccupancy)
    ));
    assert_eq!(weight(database, stock).await, Some(960_000));
}

#[tokio::test]
async fn a_conflicting_page_rolls_back_all_deltas_and_divergence_preserves_the_last_charge() {
    let fixture = Fixture::new().await;
    let database = &fixture.db.pool;
    let subject = Subject::new();
    let stock = spool(database, 1000).await;
    known_tag(database, stock, at(1)).await;
    fixture.source.occupancy(subject.occupied(at(2)));
    fixture.source.usage(subject.print(1, at(2), 76.0));
    fixture.receiver().catch_up(database).await.unwrap();
    fixture.source.usage(subject.print(2, at(2), 74.0));
    fixture.source.usage(subject.print(2, at(2), 70.0));
    assert!(matches!(
        fixture.receiver().catch_up(database).await,
        Err(CatchUpError::Conflict)
    ));
    assert_eq!(weight(database, stock).await, Some(960_000));
    let position: i64 = owner_sql!(
        database,
        sqlx::query_scalar(
            "select position from filament_machines_checkpoints where feed = 'usage'"
        ),
        fetch_one
    )
    .unwrap();
    assert_eq!(position, 1);
    fixture.source.rotate_usage();
    assert!(matches!(
        fixture.receiver().catch_up(database).await,
        Err(CatchUpError::Usage(usage::ReadError::DifferentHistory))
    ));
    assert_eq!(weight(database, stock).await, Some(960_000));
}

#[tokio::test]
async fn attached_slots_move_only_known_stock_and_drying_records_an_interruption() {
    let fixture = Fixture::new().await;
    let database = &fixture.db.pool;
    let subject = Subject::new();
    let stock = spool(database, 1000).await;
    known_tag(database, stock, at(1)).await;
    set_placed_at(database, stock, at(1)).await;
    let observed = subject.occupied(at(2));
    fixture.source.set_current(subject.current(at(2)));
    fixture.source.occupancy(observed);
    let interval = AmsDryingInterval {
        id: Uuid::new_v4().into(),
        revision: NonZeroU64::MIN,
        run: Uuid::new_v4().into(),
        machine: subject.machine,
        position: subject.target().position,
        unit_name: "AMS A".into(),
        tag: Some(source::tag()),
        present_from: at(2),
        state: DryingState::Open,
        target_celsius: Some(55.try_into().unwrap()),
    };
    fixture
        .source
        .material(MaterialFact::AmsDrying(interval.clone()));
    let receiver = Arc::new(fixture.receiver());
    receiver.catch_up(database).await.unwrap();
    let owner = fixture.owner(Some(receiver));
    let slot = owner
        .resolve_slot(&fixture.caller(), &subject.target())
        .await
        .unwrap();
    assert!(slot.place.is_some());
    assert_eq!(slot.placed[0].spool, stock.into());
    assert_eq!(slot.tagged.unwrap().spool, stock.into());

    fixture
        .source
        .material(MaterialFact::AmsDrying(AmsDryingInterval {
            revision: NonZeroU64::new(2).unwrap(),
            state: DryingState::UncertainAfter(at(3)),
            ..interval.clone()
        }));
    fixture.receiver().catch_up(database).await.unwrap();
    let entry: Uuid = owner_sql!(
        database,
        sqlx::query_scalar("select id from drying_entries where ams_spot_id = $1")
            .bind(Uuid::from(interval.id)),
        fetch_one
    )
    .unwrap();
    let result = owner
        .result(
            &fixture.caller(),
            DryingSubject::Spool(stock.into()),
            DryingResultId::Entry(entry.into()),
        )
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        result.participation.end,
        ParticipationEnd::InterruptedAfter(at(3))
    );
    assert_eq!(result.review, Some(ReviewReason::Interrupted));
    assert_eq!(result.conditions.measured_peak_celsius, None);
    assert_eq!(result.conditions.target_celsius, interval.target_celsius);
}

#[tokio::test]
async fn reverse_invalidation_tracks_commits_and_detected_restores() {
    let fixture = Fixture::new().await;
    let db = &fixture.db.pool;
    let reader = ChangesReader::new(db.clone());
    let before = reader.current().await.unwrap();
    let id = spool(db, 1000).await;
    let committed = reader.current().await.unwrap();
    assert_eq!(
        reader.changes_since(Some(before)).await.unwrap(),
        InventoryChange::Changed(committed)
    );
    owner_sql!(db, |pool| {
        let mut transaction = pool.begin().await.unwrap();
        sqlx::query("update spools set remaining_weight_grams = 123 where id = $1")
            .bind(id)
            .execute(&mut *transaction)
            .await
            .unwrap();
        transaction.rollback().await.unwrap();
    });
    assert_eq!(
        reader.changes_since(Some(committed)).await.unwrap(),
        InventoryChange::Unchanged(committed)
    );
    fence_divergent_restore(db).await.unwrap();
    let restored = reader.current().await.unwrap();
    assert_ne!(restored, committed);
    assert_eq!(
        reader.changes_since(Some(committed)).await.unwrap(),
        InventoryChange::Reset(restored)
    );
}

#[tokio::test]
async fn reopening_owner_storage_preserves_the_feed_checkpoint_and_change_watermark() {
    let mut fixture = Fixture::new().await;
    let subject = Subject::new();
    let db = &fixture.db.pool;
    let stock = spool(db, 1000).await;
    known_tag(db, stock, at(1)).await;
    fixture.source.occupancy(subject.occupied(at(2)));
    fixture.source.usage(subject.print(1, at(2), 76.0));
    fixture.receiver().catch_up(db).await.unwrap();
    let committed = ChangesReader::new(db.clone()).current().await.unwrap();
    assert_eq!(weight(db, stock).await, Some(960_000));

    fixture.db.reopen().await;
    let db = &fixture.db.pool;
    db.migrate().await.unwrap();
    assert_eq!(
        ChangesReader::new(db.clone())
            .changes_since(Some(committed))
            .await
            .unwrap(),
        InventoryChange::Unchanged(committed)
    );
    let checkpoint: i64 = owner_sql!(
        db,
        sqlx::query_scalar(
            "select position from filament_machines_checkpoints where feed = 'usage'"
        ),
        fetch_one
    )
    .unwrap();
    assert_eq!(checkpoint, 1);
    fixture.receiver().catch_up(db).await.unwrap();
    assert_eq!(weight(db, stock).await, Some(960_000));
}

async fn charge(
    owner: &Owner,
    caller: &prism3d_contracts::host::identity_v1::Caller,
    key: UsageKey,
) -> prism3d_contracts::filament::ledger_v1::Charge {
    let row = owner.attribution(caller, key).await.unwrap().unwrap();
    let Mapping::Assigned(charge) = row.mapping else {
        panic!("the charge must be assigned")
    };
    charge
}

async fn spool(db: &Database, net: i32) -> Uuid {
    let insert = match db {
        Database::Postgres(_) => {
            "insert into spools (id, starting_weight_grams, remaining_weight_grams, bought_as)
             values ($2, $1, $1, 'spool') returning id"
        }
        Database::Sqlite(_) => {
            "insert into spools (id, starting_weight_grams, remaining_weight_grams, bought_as, code)
             values ($2, $1, $1, 'spool', (select code from available_spool_code)) returning id"
        }
    };
    owner_sql!(
        db,
        sqlx::query_scalar(insert).bind(net).bind(Uuid::new_v4()),
        fetch_one
    )
    .unwrap()
}

async fn weight(db: &Database, spool: Uuid) -> Option<i64> {
    owner_sql!(
        db,
        sqlx::query_scalar(
            "select cast(round(remaining_weight_grams * 1000) as bigint) from spools where id = $1"
        )
        .bind(spool),
        fetch_optional
    )
    .unwrap()
}

async fn known_tag(db: &Database, spool: Uuid, at: DateTime<Utc>) {
    let tag = source::tag();
    let insert = "insert into spool_tags (id, spool_id, kind, value, created_at)
                  values ($5, $1, $2, $3, $4)";
    owner_sql!(
        db,
        |time| sqlx::query(insert)
            .bind(spool)
            .bind(tag.kind)
            .bind(tag.value)
            .bind(time(at))
            .bind(Uuid::new_v4()),
        execute
    )
    .unwrap();
}

async fn set_placed_at(db: &Database, spool: Uuid, at: DateTime<Utc>) {
    owner_sql!(
        db,
        |time| sqlx::query("update spools set placed_at = $2 where id = $1")
            .bind(spool)
            .bind(time(at)),
        execute
    )
    .unwrap();
}
