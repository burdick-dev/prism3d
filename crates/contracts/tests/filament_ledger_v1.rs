use std::{
    future::Future,
    num::{NonZeroU32, NonZeroU64},
    pin::Pin,
};

use prism3d_contracts::{
    filament::{
        ledger_v1::{
            Attribution, CarryUsage, Charge, InventoryDelta, LedgerAction, LedgerCommand,
            LedgerError, LedgerReceipt, Mapping, ReplaceSpool, ResolveAttribution,
            RevisionDecision, Unassigned, UsageKey, UsageLedger, VERSION,
        },
        stock_v1::{Mass, SpoolId},
    },
    host::identity_v1::Caller,
    machines::usage_v1::{
        ChangePage, CommittedChange, Cursor, History, PlannedGrams, Position, ReadError,
        ReplayWindow, UsageOutcome, UsageRevision,
    },
};
use uuid::Uuid;

fn id(value: u128) -> Uuid {
    Uuid::from_u128(value)
}

fn grams(value: u64) -> Mass {
    Mass(value * 1000)
}

fn usage(revision: u64, amount: f64) -> UsageRevision {
    UsageRevision {
        fact_id: id(4).into(),
        revision: NonZeroU64::new(revision).unwrap(),
        machine_id: id(6).into(),
        job_id: id(7).into(),
        position: Position {
            holder: "external".try_into().unwrap(),
            unit_serial: None,
            slot: NonZeroU32::MIN,
        },
        occupancy_observed_at: None,
        tag: None,
        percentages: None,
        planned_grams: Some(PlannedGrams::try_from(amount).unwrap()),
        outcome: UsageOutcome::Finished,
    }
}

fn attribution(mapping: Mapping) -> Attribution {
    Attribution {
        key: UsageKey {
            source: id(2).into(),
            fact: id(4).into(),
        },
        revision: id(3).into(),
        evidence: usage(2, 40.0),
        mapping,
    }
}

fn charged(reported: u64, taken: u64) -> Charge {
    Charge::new(
        id(8).into(),
        NonZeroU64::new(1_000_000).unwrap(),
        Some(grams(reported)),
        grams(taken),
    )
    .unwrap()
}

#[test]
fn replacing_a_spool_then_revising_deducts_only_the_difference_on_the_original_basis() {
    let replacement: SpoolId = id(9).into();
    let transfer = charged(40, 40).on_replacement(replacement, grams(500));
    assert_eq!(transfer.delta, InventoryDelta::Deduct(grams(40)));
    assert_eq!(transfer.charge.spool(), replacement);
    assert_eq!(transfer.charge.original_net_milligrams().get(), 1_000_000);
    let correction = transfer.charge.revise(Some(grams(60)), grams(460));
    assert_eq!(correction.delta, InventoryDelta::Deduct(grams(20)));
    assert_eq!(correction.charge.reported(), Some(grams(60)));
    assert_eq!(correction.charge.deducted(), grams(60));
    assert_eq!(
        correction.charge.revise(Some(grams(60)), grams(440)).delta,
        InventoryDelta::None
    );
}

#[test]
fn a_clamped_or_history_only_replacement_can_refund_only_what_it_deducted() {
    let replacement = id(9).into();
    let clamped = charged(40, 40).on_replacement(replacement, grams(5));
    assert_eq!(clamped.delta, InventoryDelta::Deduct(grams(5)));
    assert_eq!(
        clamped.charge.revise(Some(grams(20)), grams(0)).delta,
        InventoryDelta::None
    );
    assert_eq!(
        clamped.charge.revise(None, grams(0)).delta,
        InventoryDelta::Refund(grams(5))
    );
    let history_only = charged(40, 40).on_replacement(replacement, grams(0));
    assert_eq!(history_only.delta, InventoryDelta::None);
    assert_eq!(
        history_only.charge.revise(None, grams(500)).delta,
        InventoryDelta::None
    );
    assert_eq!(
        history_only
            .charge
            .revise(Some(grams(60)), grams(500))
            .delta,
        InventoryDelta::Deduct(grams(20))
    );
}

#[test]
fn an_exhausted_spool_does_not_accrue_a_debt_and_invalid_charges_are_rejected() {
    let revised = charged(40, 40).revise(Some(grams(60)), grams(3));
    assert_eq!(revised.delta, InventoryDelta::Deduct(grams(3)));
    assert_eq!(revised.charge.deducted(), grams(43));
    assert_eq!(
        revised.charge.revise(Some(grams(60)), grams(100)).delta,
        InventoryDelta::None
    );
    assert_eq!(
        Charge::new(id(8).into(), NonZeroU64::MIN, None, grams(1)),
        Err(LedgerError::Conflict)
    );
}

#[test]
fn attribution_keeps_ambiguous_usage_unassigned_until_exact_review() {
    let unassigned = attribution(Mapping::Unassigned(Unassigned::AmbiguousOccupancy));
    assert_eq!(
        unassigned.mapping,
        Mapping::Unassigned(Unassigned::AmbiguousOccupancy)
    );
    assert_eq!(
        unassigned.check_revision(unassigned.key.source, &usage(3, 60.0)),
        Ok(RevisionDecision::Apply)
    );
    let resolve = ResolveAttribution {
        key: unassigned.key,
        expected: unassigned.revision,
        spool: id(8).into(),
    };
    assert_eq!(unassigned.check_resolution(resolve), Ok(()));
    let updated = Attribution {
        revision: id(5).into(),
        ..unassigned.clone()
    };
    assert_eq!(
        updated.check_resolution(resolve),
        Err(LedgerError::Conflict)
    );
    let assigned = attribution(Mapping::Assigned(charged(40, 40)));
    assert_eq!(
        assigned.check_resolution(resolve),
        Err(LedgerError::Conflict)
    );
}

#[test]
fn only_new_revisions_of_the_same_fact_are_actionable() {
    let current = attribution(Mapping::Assigned(charged(40, 40)));
    let source = current.key.source;
    assert_eq!(
        current.check_revision(source, &usage(1, 20.0)),
        Ok(RevisionDecision::Stale)
    );
    assert_eq!(
        current.check_revision(source, &usage(2, 40.0)),
        Ok(RevisionDecision::Duplicate)
    );
    assert_eq!(
        current.check_revision(source, &usage(2, 60.0)),
        Err(LedgerError::Conflict)
    );
    let wrong_job = UsageRevision {
        job_id: id(15).into(),
        ..usage(3, 60.0)
    };
    assert_eq!(
        current.check_revision(source, &wrong_job),
        Err(LedgerError::Conflict)
    );
    assert_eq!(
        current.check_revision(id(16).into(), &usage(3, 60.0)),
        Err(LedgerError::Conflict)
    );
}

#[test]
fn restore_and_expiry_do_not_supply_a_revision_to_a_charged_spool() {
    let current = attribution(Mapping::Assigned(charged(40, 40)));
    let history = History {
        source: current.key.source,
        generation: id(21).into(),
    };
    let cursor = Cursor {
        version: 1,
        history,
        position: 2,
    };
    let window = ReplayWindow {
        history,
        floor: 2,
        tail: 3,
    };
    let records = vec![CommittedChange {
        position: 3,
        record_version: 1,
        usage: usage(3, 60.0),
    }];
    assert_eq!(
        ChangePage::from_committed(
            ReplayWindow {
                history: History {
                    generation: id(22).into(),
                    ..history
                },
                ..window
            },
            Some(cursor),
            records.clone(),
        ),
        Err(ReadError::DifferentHistory)
    );
    assert_eq!(
        ChangePage::from_committed(ReplayWindow { floor: 3, ..window }, Some(cursor), vec![]),
        Err(ReadError::CursorExpired)
    );
    let page = ChangePage::from_committed(window, Some(cursor), records).unwrap();
    assert_eq!(page.next().position, 3);
    assert_eq!(
        current.check_revision(page.next().history.source, &page.changes()[0].usage),
        Ok(RevisionDecision::Apply)
    );
}

#[test]
fn a_retry_cannot_reuse_the_replacement_id_to_change_the_carry_policy() {
    let replacement = ReplaceSpool {
        from: id(8).into(),
        replacement: id(9).into(),
        carry_usage: CarryUsage::Carry,
    };
    let request = LedgerCommand {
        id: id(10).into(),
        action: LedgerAction::Replace(replacement),
    };
    assert_eq!(request.check_retry(request), Ok(()));
    let changed = LedgerCommand {
        action: LedgerAction::Replace(ReplaceSpool {
            carry_usage: CarryUsage::KeepHistoryOnly,
            ..replacement
        }),
        ..request
    };
    assert_eq!(changed.check_retry(request), Err(LedgerError::Conflict));
}

type ReadCall = for<'a> fn(
    &'a dyn UsageLedger,
    &'a Caller,
    UsageKey,
) -> Pin<
    Box<dyn Future<Output = Result<Option<Attribution>, LedgerError>> + Send + 'a>,
>;
type ApplyCall = for<'a> fn(
    &'a dyn UsageLedger,
    &'a Caller,
    LedgerCommand,
) -> Pin<
    Box<dyn Future<Output = Result<LedgerReceipt, LedgerError>> + Send + 'a>,
>;

#[test]
fn v1_pins_the_distinct_review_and_command_shapes() {
    let _: ReadCall = |port, caller, key| port.attribution(caller, key);
    let _: ApplyCall = |port, caller, command| port.apply(caller, command);
    let request = LedgerAction::Resolve(ResolveAttribution {
        key: attribution(Mapping::Unassigned(Unassigned::MissingSpool)).key,
        expected: id(3).into(),
        spool: id(8).into(),
    });
    match request {
        LedgerAction::Resolve(ResolveAttribution {
            key,
            expected,
            spool,
        }) => {
            assert_eq!(key.fact, id(4).into());
            assert_eq!(expected, id(3).into());
            assert_eq!(spool, id(8).into());
        }
        LedgerAction::Replace(_) => panic!("review is not a replacement"),
    }
    assert_eq!(VERSION, 1);
}
