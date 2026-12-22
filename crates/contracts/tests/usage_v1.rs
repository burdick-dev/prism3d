use std::future::{Future, ready};
use std::num::{NonZeroU32, NonZeroU64};
use std::pin::Pin;
use std::task::{Context, Poll, Waker};

use chrono::{DateTime, Utc};
use prism3d_contracts::machines::usage_v1::{
    AmsSerial, ChangePage, CommittedChange, Cursor, FeedId, FilamentUsageGrant, History,
    HistoryGeneration, HolderKey, InvalidPlannedGrams, MachinesUsageAccess, PAGE_LIMIT,
    Percentages, PlannedGrams, Position, ReadError, RemainingPercent, ReplayWindow, ReportedTag,
    UsageFactId, UsageOutcome, UsageReader, UsageRevision, VERSION, bind_filament_usage,
};
use prism3d_contracts::machines::{JobId, MachineId};
use uuid::Uuid;

fn history() -> History {
    History {
        source: Uuid::from_u128(1).into(),
        generation: Uuid::from_u128(2).into(),
    }
}

fn window(floor: u64, tail: u64) -> ReplayWindow {
    ReplayWindow {
        history: history(),
        floor,
        tail,
    }
}

fn cursor(position: u64) -> Cursor {
    Cursor {
        version: 1,
        history: history(),
        position,
    }
}

fn change(position: u64) -> CommittedChange {
    CommittedChange {
        position,
        // The published V1 fixture must not follow VERSION automatically.
        record_version: 1,
        usage: UsageRevision {
            fact_id: Uuid::from_u128(9).into(),
            revision: NonZeroU64::new(position).unwrap(),
            machine_id: Uuid::from_u128(10).into(),
            job_id: Uuid::from_u128(11).into(),
            position: Position {
                holder: "ams:0".try_into().unwrap(),
                unit_serial: Some("fixture-ams".try_into().unwrap()),
                slot: NonZeroU32::MIN,
            },
            occupancy_observed_at: Some(DateTime::UNIX_EPOCH),
            tag: Some(ReportedTag {
                kind: "bambu_rfid".into(),
                value: "fixture-tag".into(),
            }),
            percentages: Some(Percentages {
                at_start: 50.0.try_into().unwrap(),
                latest: 30.0.try_into().unwrap(),
            }),
            planned_grams: Some(42.0.try_into().unwrap()),
            outcome: UsageOutcome::Finished,
        },
    }
}

// External client: exact field and variant shapes without `..` or `_` catch-alls.
// These intentionally pin all V1 Rust shapes, not a new serialization format.
#[test]
fn published_v1_usage_shape() {
    let CommittedChange {
        position,
        record_version,
        usage,
    } = change(1);
    let UsageRevision {
        fact_id,
        revision,
        machine_id,
        job_id,
        position:
            Position {
                holder,
                unit_serial,
                slot,
            },
        occupancy_observed_at,
        tag,
        percentages,
        planned_grams,
        outcome,
    } = usage;
    let _: (UsageFactId, NonZeroU64, MachineId, JobId) = (fact_id, revision, machine_id, job_id);
    let _: (&HolderKey, &Option<AmsSerial>, NonZeroU32) = (&holder, &unit_serial, slot);
    assert_eq!(Uuid::from(fact_id), Uuid::from_u128(9));
    assert_eq!(Uuid::from(machine_id), Uuid::from_u128(10));
    assert_eq!(Uuid::from(job_id), Uuid::from_u128(11));
    assert_eq!(holder.as_ref(), "ams:0");
    assert_eq!(unit_serial.unwrap().as_ref(), "fixture-ams");
    let _: (Option<DateTime<Utc>>, Option<PlannedGrams>) = (occupancy_observed_at, planned_grams);
    let ReportedTag { kind, value } = tag.unwrap();
    let _: (String, String) = (kind, value);
    let Percentages { at_start, latest } = percentages.unwrap();
    let _: (RemainingPercent, RemainingPercent) = (at_start, latest);
    let _: u64 = position;
    assert_eq!(record_version, 1_u16);
    assert_eq!(VERSION, 1_u16);
    assert_eq!(PAGE_LIMIT, 256_usize);
    let settled = match outcome {
        UsageOutcome::InProgress => false,
        UsageOutcome::Finished | UsageOutcome::EndedWithoutSuccess => true,
    };
    assert!(settled);
}

#[test]
fn usage_distinguishes_zero_planned_grams_from_missing_and_rejects_invalid_values() {
    for invalid in [-0.01, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert_eq!(PlannedGrams::try_from(invalid), Err(InvalidPlannedGrams));
    }
    let mut usage = change(1).usage;
    usage.planned_grams = Some(PlannedGrams::try_from(0.0).unwrap());
    assert_eq!(usage.planned_grams.map(f64::from), Some(0.0));
    usage.planned_grams = None;
    assert_eq!(usage.planned_grams.map(f64::from), None);
}

#[test]
fn published_v1_recovery_shape() {
    let Cursor {
        version,
        history: saved,
        position,
    } = cursor(1);
    let ReplayWindow {
        history,
        floor,
        tail,
    } = window(0, 1);
    let History { source, generation } = history;
    let _: (FeedId, HistoryGeneration, u64, u64, u64) = (source, generation, position, floor, tail);
    assert_eq!(Uuid::from(source), Uuid::from_u128(1));
    assert_eq!(Uuid::from(generation), Uuid::from_u128(2));
    assert_eq!(saved, history);
    assert_eq!(version, 1_u16);
    let unsupported_version = match ReadError::UnsupportedRecordVersion(2) {
        ReadError::UnsupportedCursorVersion(n) | ReadError::UnsupportedRecordVersion(n) => Some(n),
        ReadError::Forbidden
        | ReadError::Unavailable
        | ReadError::DifferentHistory
        | ReadError::CursorExpired
        | ReadError::InvalidHistory => None,
    };
    assert_eq!(unsupported_version, Some(2_u16));
}

struct Reader {
    access: MachinesUsageAccess,
    committed: Option<Vec<CommittedChange>>,
}

impl UsageReader for Reader {
    fn read_changes(
        &self,
        grant: &FilamentUsageGrant,
        after: Option<Cursor>,
    ) -> Pin<Box<dyn Future<Output = Result<ChangePage, ReadError>> + Send + '_>> {
        Box::pin(ready(self.access.authorize(grant).and_then(|()| {
            let committed = self.committed.as_ref().ok_or(ReadError::Unavailable)?;
            let window = window(0, committed.len() as u64);
            let start = window.resume_after(after)? as usize;
            ChangePage::from_committed(
                window,
                after,
                committed
                    .iter()
                    .skip(start)
                    .take(PAGE_LIMIT)
                    .cloned()
                    .collect(),
            )
        })))
    }
}

fn read(
    reader: &dyn UsageReader,
    grant: &FilamentUsageGrant,
    after: Option<Cursor>,
) -> Result<ChangePage, ReadError> {
    let Poll::Ready(result) = reader
        .read_changes(grant, after)
        .as_mut()
        .poll(&mut Context::from_waker(Waker::noop()))
    else {
        panic!("fixture does not perform I/O");
    };
    result
}

#[test]
fn only_the_bound_filament_grant_can_read_even_when_owner_is_down() {
    let (grant, access) = bind_filament_usage();
    let (other_grant, _) = bind_filament_usage();
    let mut reader = Reader {
        access,
        committed: None,
    };
    assert_eq!(read(&reader, &other_grant, None), Err(ReadError::Forbidden));
    assert_eq!(read(&reader, &grant, None), Err(ReadError::Unavailable));
    reader.committed = Some(vec![]);
    assert!(read(&reader, &grant, None).unwrap().changes().is_empty());
}

#[test]
fn restart_reads_missed_commits_and_redelivers_uncheckpointed_revisions() {
    let (grant, access) = bind_filament_usage();
    let mut reader = Reader {
        access,
        committed: Some(vec![change(1)]),
    };
    let saved = read(&reader, &grant, None).unwrap().next();
    let committed = reader.committed.as_mut().unwrap();
    committed.push(change(2));
    // No notice. Resume with only the durable checkpoint after a restart.
    let (grant, access) = bind_filament_usage();
    let reader = Reader {
        access,
        committed: reader.committed,
    };
    let page = read(&reader, &grant, Some(saved)).unwrap();
    assert_eq!(page.changes(), &[change(2)]);
    // If the receiver's transaction didn't commit, the same revision is delivered again.
    assert_eq!(read(&reader, &grant, Some(saved)).unwrap(), page);
    assert_eq!(page.next(), cursor(2));
    assert!(!page.more());
    assert!(
        read(&reader, &grant, Some(page.next()))
            .unwrap()
            .changes()
            .is_empty()
    );
}

#[test]
fn pages_are_bounded_and_resume_after_the_last_delivered_position() {
    let (grant, access) = bind_filament_usage();
    let reader = Reader {
        access,
        committed: Some((1..=257).map(change).collect()),
    };
    let first = read(&reader, &grant, None).unwrap();
    assert_eq!(first.changes().len(), 256);
    assert_eq!(first.next(), cursor(256));
    assert!(first.more());
    let last = read(&reader, &grant, Some(first.next())).unwrap();
    assert_eq!(last.changes(), &[change(257)]);
    assert_eq!(last.next(), cursor(257));
    assert!(!last.more());
}

#[test]
fn older_observation_time_does_not_hide_a_later_commit() {
    let first = change(1);
    let mut late = change(2);
    late.usage.occupancy_observed_at = Some(DateTime::from_timestamp(-60, 0).unwrap());
    let w = window(0, 2);
    let page = ChangePage::from_committed(w, None, vec![first.clone(), late.clone()]).unwrap();
    assert_eq!(page.changes(), &[first, late.clone()]);
    let resumed = ChangePage::from_committed(w, Some(cursor(1)), vec![late.clone()]).unwrap();
    assert_eq!(resumed.changes(), &[late]);
    assert_eq!(resumed.next(), cursor(2));
}

#[test]
fn restore_and_expiry_do_not_turn_into_empty_success() {
    let w = window(5, 7);
    let other_source = History {
        source: Uuid::nil().into(),
        ..w.history
    };
    let restored = History {
        generation: Uuid::nil().into(),
        ..w.history
    };
    for history in [other_source, restored] {
        assert_eq!(
            w.resume_after(Some(Cursor {
                history,
                ..cursor(6)
            })),
            Err(ReadError::DifferentHistory)
        );
    }
    assert_eq!(w.resume_after(None), Err(ReadError::CursorExpired));
    assert_eq!(
        w.resume_after(Some(cursor(4))),
        Err(ReadError::CursorExpired)
    );
    assert_eq!(w.resume_after(Some(cursor(5))), Ok(5));
    assert_eq!(
        w.resume_after(Some(cursor(8))),
        Err(ReadError::InvalidHistory)
    );
    assert_eq!(
        window(2, 1).resume_after(None),
        Err(ReadError::InvalidHistory)
    );
}

#[test]
fn unsupported_checkpoint_cannot_advance_on_the_same_history() {
    let future = Cursor {
        version: 2,
        ..cursor(1)
    };
    assert_eq!(
        ChangePage::from_committed(window(0, 2), Some(future), vec![change(2)]),
        Err(ReadError::UnsupportedCursorVersion(2))
    );
}

#[test]
fn short_disordered_and_unsupported_pages_cannot_advance() {
    let w = window(0, 2);
    for rows in [
        vec![change(1)],
        vec![change(2), change(1)],
        vec![change(1), change(1)],
    ] {
        assert_eq!(
            ChangePage::from_committed(w, None, rows),
            Err(ReadError::InvalidHistory)
        );
    }
    let unsupported = CommittedChange {
        record_version: 2,
        ..change(2)
    };
    assert_eq!(
        ChangePage::from_committed(w, None, vec![change(1), unsupported]),
        Err(ReadError::UnsupportedRecordVersion(2))
    );
}
