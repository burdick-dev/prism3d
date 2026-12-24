//! Filament accounting cases formerly exercised by writing Machines' private tables.

use chrono::TimeDelta;
use prism3d_contracts::{
    filament::{
        ledger_v1::{
            CarryUsage, LedgerAction, LedgerCommand, LedgerError, LedgerReceipt, Mapping,
            ReplaceSpool, ResolveAttribution, Unassigned, UsageLedger,
        },
        stock_v1::Mass,
    },
    machines::{
        materials_v1::{Occupancy, OccupancyRevision},
        usage_v1::{ReadError, UsageOutcome, UsageRevision},
    },
};
use uuid::Uuid;

use super::{Fixture, Subject, at, charge, known_tag, spool, weight};

#[tokio::test]
async fn an_unidentified_holder_cannot_assign_an_untagged_print() {
    let fixture = Fixture::new().await;
    let pool = &fixture.db.pool;
    let subject = Subject::new();
    fixture.source.occupancy(OccupancyRevision {
        state: Occupancy::Loaded { tag: None },
        ..subject.occupied(at(2))
    });
    fixture.source.usage(UsageRevision {
        tag: None,
        ..subject.print(1, at(2), 78.0)
    });
    fixture.receiver().catch_up(pool).await.unwrap();
    let owner = fixture.owner(None);
    let attribution = owner
        .attribution(&fixture.caller(), fixture.key(&subject))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        attribution.mapping,
        Mapping::Unassigned(Unassigned::MissingOccupancy)
    );
}

#[tokio::test]
async fn the_same_tag_reported_in_two_slots_cannot_assign_usage() {
    let fixture = Fixture::new().await;
    let pool = &fixture.db.pool;
    let subject = Subject::new();
    let stock = spool(pool, 1000).await;
    known_tag(pool, stock, at(1)).await;
    let mut other = subject.occupied(at(2));
    other.position.slot = 2.try_into().unwrap();
    fixture.source.occupancy(subject.occupied(at(2)));
    fixture.source.occupancy(other);
    fixture.source.usage(subject.print(1, at(2), 78.0));
    fixture.receiver().catch_up(pool).await.unwrap();
    let attribution = fixture
        .owner(None)
        .attribution(&fixture.caller(), fixture.key(&subject))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        attribution.mapping,
        Mapping::Unassigned(Unassigned::AmbiguousOccupancy)
    );
    assert_eq!(weight(pool, stock).await, Some(1_000_000));
}

#[tokio::test]
async fn occupancy_a_microsecond_before_the_print_is_not_the_prints_exact_evidence() {
    let fixture = Fixture::new().await;
    let pool = &fixture.db.pool;
    let subject = Subject::new();
    let stock = spool(pool, 1000).await;
    known_tag(pool, stock, at(1)).await;
    let earlier = at(2);
    let observed = earlier + TimeDelta::microseconds(1);
    fixture.source.occupancy(OccupancyRevision {
        state: Occupancy::Empty,
        ..subject.occupied(earlier)
    });
    fixture.source.occupancy(subject.occupied(observed));
    fixture.source.usage(subject.print(1, observed, 78.0));
    fixture.receiver().catch_up(pool).await.unwrap();

    let assigned = charge(
        &fixture.owner(None),
        &fixture.caller(),
        fixture.key(&subject),
    )
    .await;
    assert_eq!(assigned.spool(), stock.into());
    assert_eq!(assigned.deducted(), Mass(20_000));
}

#[tokio::test]
async fn equally_recent_observations_of_one_slot_do_not_choose_a_charge() {
    let fixture = Fixture::new().await;
    let pool = &fixture.db.pool;
    let subject = Subject::new();
    let stock = spool(pool, 1000).await;
    known_tag(pool, stock, at(1)).await;
    fixture.source.occupancy(subject.occupied(at(2)));
    fixture.source.occupancy(subject.occupied(at(2)));
    fixture.source.usage(subject.print(1, at(2), 78.0));
    fixture.receiver().catch_up(pool).await.unwrap();

    let attribution = fixture
        .owner(None)
        .attribution(&fixture.caller(), fixture.key(&subject))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        attribution.mapping,
        Mapping::Unassigned(Unassigned::AmbiguousOccupancy)
    );
    assert_eq!(weight(pool, stock).await, Some(1_000_000));
}

#[tokio::test]
async fn occupancy_revisions_cannot_change_their_subject_or_advance_on_conflict() {
    let fixture = Fixture::new().await;
    let pool = &fixture.db.pool;
    let subject = Subject::new();
    let observation = subject.occupied(at(2));
    fixture.source.occupancy(observation.clone());
    fixture.source.occupancy(OccupancyRevision {
        revision: observation.revision.saturating_add(1),
        ..observation.clone()
    });
    fixture.receiver().catch_up(pool).await.unwrap();
    let read = || async {
        crate::owner_sql!(pool, sqlx::query_as::<_, (i64, i64)>(
            "select position, (select cast(revision as bigint) from filament_occupancy_evidence)
             from filament_machines_checkpoints where feed = 'materials'",
        ), fetch_one)
    };
    assert_eq!(read().await.unwrap(), (2, 2));
    fixture.source.occupancy(OccupancyRevision {
        state: Occupancy::Empty,
        revision: observation.revision.saturating_add(2),
        ..observation
    });
    assert!(matches!(
        fixture.receiver().catch_up(pool).await,
        Err(filament_service::machines::CatchUpError::Conflict)
    ));
    assert_eq!(read().await.unwrap(), (2, 2));
}

#[tokio::test]
async fn an_estimate_charges_only_on_success_and_only_when_within_the_per_position_limit() {
    let fixture = Fixture::new().await;
    let db = &fixture.db.pool;
    let subject = Subject::new();
    let stock = spool(db, 1000).await;
    known_tag(db, stock, at(1)).await;
    fixture.source.occupancy(subject.occupied(at(2)));
    let key = fixture.key(&subject);
    let owner = fixture.owner(None);
    let caller = fixture.caller();
    let receiver = fixture.receiver();

    for (revision, outcome, amount) in [
        (1, UsageOutcome::InProgress, 42.0),
        (2, UsageOutcome::EndedWithoutSuccess, 42.0),
        (3, UsageOutcome::Finished, 100_001.0),
    ] {
        fixture
            .source
            .usage(estimate(&subject, revision, outcome, amount));
        receiver.catch_up(db).await.unwrap();
        assert_eq!(charge(&owner, &caller, key).await.reported(), None);
        assert_eq!(weight(db, stock).await, Some(1_000_000));
    }
    fixture
        .source
        .usage(estimate(&subject, 4, UsageOutcome::Finished, 42.0));
    receiver.catch_up(db).await.unwrap();
    assert_eq!(
        charge(&owner, &caller, key).await.reported(),
        Some(Mass(42_000))
    );
    assert_eq!(weight(db, stock).await, Some(958_000));
}

#[tokio::test]
async fn coalesced_usage_respects_remaining_stock_and_never_refunds_an_uncarried_amount() {
    let fixture = Fixture::new().await;
    let db = &fixture.db.pool;
    let subject = Subject::new();
    let stock = spool(db, 60).await;
    known_tag(db, stock, at(1)).await;
    fixture.source.occupancy(subject.occupied(at(2)));
    let first = estimate(&subject, 1, UsageOutcome::Finished, 50.0);
    let second = UsageRevision {
        fact_id: Uuid::new_v4().into(),
        job_id: Uuid::new_v4().into(),
        ..first.clone()
    };
    fixture.source.usage(first);
    fixture.source.usage(second.clone());
    let owner = fixture.owner(None);
    let caller = fixture.caller();
    let second_key = prism3d_contracts::filament::ledger_v1::UsageKey {
        source: fixture.source.usage_id(),
        fact: second.fact_id,
    };
    let receiver = fixture.receiver();
    receiver.catch_up(db).await.unwrap();
    assert_eq!(weight(db, stock).await, Some(0));
    assert_eq!(
        charge(&owner, &caller, fixture.key(&subject))
            .await
            .deducted(),
        Mass(50_000)
    );
    assert_eq!(
        charge(&owner, &caller, second_key).await.deducted(),
        Mass(10_000)
    );

    let trimmed = estimate(&subject, 2, UsageOutcome::Finished, 20.0);
    fixture.source.usage(UsageRevision {
        fact_id: second.fact_id,
        job_id: second.job_id,
        ..trimmed
    });
    receiver.catch_up(db).await.unwrap();
    assert_eq!(weight(db, stock).await, Some(0));
    let trimmed = estimate(&subject, 3, UsageOutcome::Finished, 2.0);
    fixture.source.usage(UsageRevision {
        fact_id: second.fact_id,
        job_id: second.job_id,
        ..trimmed
    });
    receiver.catch_up(db).await.unwrap();
    assert_eq!(weight(db, stock).await, Some(8_000));
}

fn estimate(subject: &Subject, revision: u64, outcome: UsageOutcome, amount: f64) -> UsageRevision {
    UsageRevision {
        percentages: None,
        planned_grams: Some(amount.try_into().unwrap()),
        outcome,
        ..subject.print(revision, at(2), 80.0)
    }
}

#[tokio::test]
async fn explicit_review_can_resolve_a_gap_but_retry_is_scoped_to_the_same_principal_and_intent() {
    let fixture = Fixture::new().await;
    let db = &fixture.db.pool;
    let subject = Subject::new();
    let stock = spool(db, 1000).await;
    let replacement = spool(db, 500).await;
    fixture
        .source
        .usage(estimate(&subject, 1, UsageOutcome::Finished, 40.0));
    let receiver = fixture.receiver();
    receiver.catch_up(db).await.unwrap();
    let owner = fixture.owner(None);
    let caller = fixture.caller();
    let key = fixture.key(&subject);
    let row = owner.attribution(&caller, key).await.unwrap().unwrap();
    let command = LedgerCommand {
        id: Uuid::new_v4().into(),
        action: LedgerAction::Resolve(ResolveAttribution {
            key,
            expected: row.revision,
            spool: stock.into(),
        }),
    };
    let receipt = owner.apply(&caller, command).await.unwrap();
    assert_eq!(owner.apply(&caller, command).await, Ok(receipt));
    assert_eq!(
        owner.apply(&fixture.other_caller(), command).await,
        Err(LedgerError::Conflict)
    );
    assert_eq!(weight(db, stock).await, Some(960_000));
    let replacement_command = LedgerCommand {
        id: command.id,
        action: LedgerAction::Replace(ReplaceSpool {
            from: stock.into(),
            replacement: replacement.into(),
            carry_usage: CarryUsage::KeepHistoryOnly,
        }),
    };
    assert_eq!(
        owner.apply(&caller, replacement_command).await,
        Err(LedgerError::Conflict)
    );
    let replace = LedgerCommand {
        id: Uuid::new_v4().into(),
        ..replacement_command
    };
    assert_eq!(
        owner.apply(&caller, replace).await,
        Ok(LedgerReceipt::Replaced {
            from: stock.into(),
            replacement: replacement.into(),
            deducted: Mass(0),
        })
    );
    assert_eq!(weight(db, replacement).await, Some(500_000));
    fixture
        .source
        .usage(estimate(&subject, 2, UsageOutcome::Finished, 60.0));
    receiver.catch_up(db).await.unwrap();
    assert_eq!(weight(db, replacement).await, Some(480_000));
}

#[tokio::test]
async fn expired_history_keeps_the_last_checkpoint_instead_of_resuming_from_the_floor() {
    let fixture = Fixture::new().await;
    let db = &fixture.db.pool;
    let subject = Subject::new();
    let stock = spool(db, 1000).await;
    known_tag(db, stock, at(1)).await;
    fixture.source.occupancy(subject.occupied(at(2)));
    fixture
        .source
        .usage(estimate(&subject, 1, UsageOutcome::Finished, 40.0));
    fixture.receiver().catch_up(db).await.unwrap();
    fixture
        .source
        .usage(estimate(&subject, 2, UsageOutcome::Finished, 60.0));
    fixture.source.hide_until(2);
    assert!(matches!(
        fixture.receiver().catch_up(db).await,
        Err(filament_service::machines::CatchUpError::Usage(
            ReadError::CursorExpired
        ))
    ));
    assert_eq!(weight(db, stock).await, Some(960_000));
    let checkpoint: i64 = crate::owner_sql!(
        db,
        sqlx::query_scalar(
            "select position from filament_machines_checkpoints where feed = 'usage'",
        ),
        fetch_one
    )
    .unwrap();
    assert_eq!(checkpoint, 1);
}
