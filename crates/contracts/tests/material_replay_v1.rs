use std::num::{NonZeroU32, NonZeroU64};

use chrono::{DateTime, Utc};
use prism3d_contracts::machines::MachineId;
use prism3d_contracts::machines::materials_v1::{
    AmsDryingInterval, CelsiusSetPoint, ChangePage, CommittedChange, Cursor, DryingIntervalId,
    DryingRunId, DryingState, History, InvalidCelsiusSetPoint, MaterialFact, Occupancy,
    OccupancyId, OccupancyRevision, Position, ReadError, ReplayWindow, ReportedTag,
};
use uuid::Uuid;

fn window() -> ReplayWindow {
    ReplayWindow {
        history: History {
            source: Uuid::from_u128(5).into(),
            generation: Uuid::from_u128(6).into(),
        },
        floor: 0,
        tail: 3,
    }
}

fn position() -> Position {
    Position {
        holder: "ams:0".try_into().unwrap(),
        unit_serial: Some("fixture-ams".try_into().unwrap()),
        slot: NonZeroU32::MIN,
    }
}

fn fill() -> CommittedChange {
    CommittedChange {
        position: 1,
        record_version: 1,
        fact: MaterialFact::Occupancy(OccupancyRevision {
            id: Uuid::from_u128(10).into(),
            revision: NonZeroU64::MIN,
            machine: Uuid::from_u128(11).into(),
            position: position(),
            observed_at: DateTime::UNIX_EPOCH,
            state: Occupancy::Loaded { tag: None },
        }),
    }
}

fn drying() -> CommittedChange {
    CommittedChange {
        position: 2,
        record_version: 1,
        fact: MaterialFact::AmsDrying(AmsDryingInterval {
            id: Uuid::from_u128(12).into(),
            revision: NonZeroU64::MIN,
            run: Uuid::from_u128(13).into(),
            machine: Uuid::from_u128(11).into(),
            position: position(),
            unit_name: "AMS fixture".into(),
            tag: None,
            present_from: DateTime::UNIX_EPOCH,
            state: DryingState::Open,
            target_celsius: Some(CelsiusSetPoint::try_from(55).unwrap()),
        }),
    }
}

#[test]
fn v1_facts_keep_full_evidence_and_typed_revisions() {
    let CommittedChange {
        position: stream_position,
        record_version,
        fact,
    } = fill();
    assert_eq!(stream_position, 1_u64);
    assert_eq!(record_version, 1_u16);
    assert_eq!(fact_id(fact), Uuid::from_u128(10));
    assert_eq!(fact_id(drying().fact), Uuid::from_u128(12));
}

fn fact_id(fact: MaterialFact) -> Uuid {
    match fact {
        MaterialFact::Occupancy(OccupancyRevision {
            id,
            revision,
            machine,
            position,
            observed_at,
            state,
        }) => {
            let _: (OccupancyId, NonZeroU64, MachineId, Position, DateTime<Utc>) =
                (id, revision, machine, position, observed_at);
            match state {
                Occupancy::Detached | Occupancy::Unreported | Occupancy::Empty => {}
                Occupancy::Loaded { tag } => {
                    let _: Option<ReportedTag> = tag;
                }
            }
            id.into()
        }
        MaterialFact::AmsDrying(AmsDryingInterval {
            id,
            revision,
            run,
            machine,
            position,
            unit_name,
            tag,
            present_from,
            state,
            target_celsius,
        }) => {
            let _: (
                DryingIntervalId,
                NonZeroU64,
                DryingRunId,
                MachineId,
                Position,
            ) = (id, revision, run, machine, position);
            let _: (
                String,
                Option<ReportedTag>,
                DateTime<Utc>,
                Option<CelsiusSetPoint>,
            ) = (unit_name, tag, present_from, target_celsius);
            assert_eq!(target_celsius.map(u32::from), Some(55));
            match state {
                DryingState::Open => {}
                DryingState::EndedAt(at) | DryingState::UncertainAfter(at) => {
                    let _: DateTime<Utc> = at;
                }
            }
            id.into()
        }
    }
}

#[test]
fn later_checkpoint_can_replay_undelivered_drying_revision_of_same_interval() {
    let start = ChangePage::from_committed(
        ReplayWindow {
            tail: 2,
            ..window()
        },
        None,
        vec![fill(), drying()],
    )
    .unwrap();
    let saved = start.next();
    let mut correction = drying();
    correction.position = 3;
    let MaterialFact::AmsDrying(ref mut interval) = correction.fact else {
        panic!("fixture changed")
    };
    interval.state = DryingState::UncertainAfter(DateTime::from_timestamp(45, 0).unwrap());
    interval.revision = NonZeroU64::new(2).unwrap();
    let read =
        || ChangePage::from_committed(window(), Some(saved), vec![correction.clone()]).unwrap();
    let next = read();
    assert_eq!(next.changes(), std::slice::from_ref(&correction));
    assert_eq!(
        fact_id(next.changes()[0].fact.clone()),
        fact_id(start.changes()[1].fact.clone())
    );
    assert_eq!(next, read());
    assert_eq!(next.next().position, 3);
    assert!(!next.more());
}

#[test]
fn zero_is_not_a_drying_set_point() {
    assert_eq!(CelsiusSetPoint::try_from(0), Err(InvalidCelsiusSetPoint));
}

#[test]
fn an_empty_feed_binds_the_first_checkpoint() {
    let empty = ReplayWindow {
        tail: 0,
        ..window()
    };
    let page = ChangePage::from_committed(empty, None, vec![]).unwrap();
    assert_eq!(
        page.next(),
        Cursor {
            version: 1,
            history: empty.history,
            position: 0
        }
    );
    assert!(page.changes().is_empty());
    assert!(!page.more());
    let received = ChangePage::from_committed(
        ReplayWindow { tail: 1, ..empty },
        Some(page.next()),
        vec![fill()],
    )
    .unwrap();
    assert_eq!(received.next().position, 1);
}

#[test]
fn material_history_refuses_usage_cursor_expiry_and_missing_occupancy() {
    let usage_history = History {
        source: Uuid::from_u128(1).into(),
        ..window().history
    };
    let usage_cursor = Cursor {
        version: 1,
        history: usage_history,
        position: 2,
    };
    assert_eq!(
        ChangePage::from_committed(window(), Some(usage_cursor), vec![]),
        Err(ReadError::DifferentHistory)
    );
    let pruned = ReplayWindow {
        floor: 1,
        ..window()
    };
    assert_eq!(
        ChangePage::from_committed(pruned, None, vec![]),
        Err(ReadError::CursorExpired)
    );
    let mut last = drying();
    last.position = 3;
    assert_eq!(
        ChangePage::from_committed(window(), None, vec![fill(), last.clone(), last.clone()]),
        Err(ReadError::InvalidHistory)
    );
    last.record_version = 2;
    assert_eq!(
        ChangePage::from_committed(window(), None, vec![fill(), drying(), last]),
        Err(ReadError::UnsupportedRecordVersion(2))
    );
}
