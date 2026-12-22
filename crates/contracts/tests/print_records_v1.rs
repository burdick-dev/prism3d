#[path = "support/dispatch.rs"]
mod fixture_data;
mod support;

use std::future::{Future, ready};
use std::num::NonZeroU64;
use std::pin::Pin;

use chrono::{DateTime, Utc};
use fixture_data::{dispatch, id};
use prism3d_contracts::machines::JobId;
use prism3d_contracts::machines::dispatch_v1::{AttemptId, DispatchBinding, MachineBinding};
use prism3d_contracts::machines::print_records_v1::{
    ChangePage, CommittedChange, Cursor, History, MachinesPrintAccess, PAGE_LIMIT,
    PrintRecordsReader, PrintRevision, ProjectsPrintGrant, ReadError, RecordedPrint,
    RecordingThreshold, ReplayWindow, VERSION, VerifiedAssociation, bind_projects_prints,
};
use prism3d_contracts::projects::protected_input_v1::{
    ExecutionState, Hold, InputError, Plate, RecordedInput, VerifiedExecution,
};
use support::resolve;

type Page<'a> = Pin<Box<dyn Future<Output = Result<ChangePage, ReadError>> + Send + 'a>>;

fn recorded() -> RecordedPrint {
    RecordedPrint {
        print: id(41),
        target: dispatch().target,
        threshold: RecordingThreshold::FirstFlow,
        recorded_at: DateTime::UNIX_EPOCH,
    }
}

fn association(print: JobId) -> VerifiedAssociation {
    VerifiedAssociation {
        print,
        attempt: id(42),
        dispatch: dispatch(),
    }
}

fn revision(
    print: RecordedPrint,
    version: u64,
    link: Option<VerifiedAssociation>,
) -> PrintRevision {
    PrintRevision::from_verified(print, NonZeroU64::new(version).unwrap(), link).unwrap()
}

fn row(position: u64, record: PrintRevision) -> CommittedChange {
    CommittedChange {
        position,
        record_version: VERSION,
        record,
    }
}

fn history() -> History {
    History {
        source: id(51),
        generation: id(52),
    }
}

fn cursor(position: u64) -> Cursor {
    Cursor {
        version: VERSION,
        history: history(),
        position,
    }
}

#[test]
fn external_v1_client_pins_the_record_and_port_shape() {
    type Read =
        for<'a> fn(&'a dyn PrintRecordsReader, &'a ProjectsPrintGrant, Option<Cursor>) -> Page<'a>;
    let _: Read = |reader, grant, after| reader.read_changes(grant, after);
    assert_eq!(VERSION, 1_u16);
    assert_eq!(PAGE_LIMIT, 256_usize);
    let recorded = recorded();
    let CommittedChange {
        position,
        record_version,
        record,
    } = row(1, revision(recorded, 1, Some(association(recorded.print))));
    assert_eq!((position, record_version), (1_u64, 1_u16));
    let RecordedPrint {
        print,
        target,
        threshold,
        recorded_at,
    } = record.print();
    let _: (JobId, MachineBinding, DateTime<Utc>) = (print, target, recorded_at);
    assert!(match threshold {
        RecordingThreshold::Acceptance | RecordingThreshold::Completion => false,
        RecordingThreshold::FirstFlow => true,
    });
    let VerifiedAssociation {
        print: linked,
        attempt,
        dispatch,
    } = record.association().unwrap();
    let _: (&JobId, &AttemptId, &DispatchBinding) = (linked, attempt, dispatch);
    assert_eq!(*linked, print);
    assert_eq!(record.revision(), NonZeroU64::MIN);
}

#[test]
fn a_link_cannot_be_paired_with_another_print_machine_or_plate_format() {
    let print = recorded();
    let real = association(print.print);
    let mut wrong_print = real.clone();
    wrong_print.print = id(99);
    let mut wrong_machine = real.clone();
    wrong_machine.dispatch.target.machine = id(99);
    let mut wrong_binding = real.clone();
    wrong_binding.dispatch.target.revision = id(99);
    let mut wrong_plate = real;
    wrong_plate.dispatch.execution.input.selection.plate = Plate::Loose;
    for bad in [wrong_print, wrong_machine, wrong_binding, wrong_plate] {
        assert_eq!(
            PrintRevision::from_verified(print, NonZeroU64::MIN, Some(bad)),
            Err(ReadError::InvalidHistory)
        );
    }
}

#[test]
fn revising_one_print_cannot_retract_or_retarget_an_existing_link() {
    let print = recorded();
    let link = association(print.print);
    let unlinked = revision(print, 1, None);
    let verified = revision(print, 2, Some(link.clone()));
    assert_eq!(verified.is_newer_than(&unlinked), Ok(true));
    assert_eq!(unlinked.is_newer_than(&verified), Ok(false));
    assert_eq!(verified.is_newer_than(&verified), Ok(false));
    let mut different_attempt = link.clone();
    different_attempt.attempt = id(99);
    let mut different_hold = link.clone();
    different_hold.dispatch.execution.execution = id(99);
    let mut different_plate = link;
    different_plate.dispatch.execution.input.selection.plate =
        Plate::Numbered(2.try_into().unwrap());
    for invalid in [
        revision(print, 2, None), // Equal revision, different evidence.
        revision(print, 3, None), // Newer revision retracts the link.
        revision(print, 2, Some(different_attempt)),
        revision(print, 3, Some(different_hold)),
        revision(print, 1, Some(different_plate)), // Conflicting stale evidence.
        revision(
            RecordedPrint {
                threshold: RecordingThreshold::Completion,
                ..print
            },
            3,
            None,
        ),
    ] {
        assert_eq!(
            invalid.is_newer_than(&verified),
            Err(ReadError::InvalidHistory)
        );
    }
}

struct HistoryReader {
    access: MachinesPrintAccess,
    history: History,
    available: bool,
    changes: Vec<CommittedChange>,
}

impl HistoryReader {
    fn read(
        &self,
        grant: &ProjectsPrintGrant,
        after: Option<Cursor>,
    ) -> Result<ChangePage, ReadError> {
        self.access.authorize(grant)?;
        if !self.available {
            return Err(ReadError::Unavailable);
        }
        let window = ReplayWindow {
            history: self.history,
            floor: 0,
            tail: self.changes.len().try_into().unwrap(),
        };
        let start = window.resume_after(after)?;
        let changes = self
            .changes
            .iter()
            .filter(|row| row.position > start)
            .take(PAGE_LIMIT)
            .cloned()
            .collect();
        ChangePage::from_committed(window, after, changes)
    }
}

impl PrintRecordsReader for HistoryReader {
    fn read_changes<'a>(
        &'a self,
        grant: &'a ProjectsPrintGrant,
        after: Option<Cursor>,
    ) -> Page<'a> {
        Box::pin(ready(self.read(grant, after)))
    }
}

fn reader() -> (ProjectsPrintGrant, HistoryReader) {
    let (grant, access) = bind_projects_prints();
    (
        grant,
        HistoryReader {
            access,
            history: history(),
            available: true,
            changes: vec![],
        },
    )
}

fn retain(
    expected: Hold,
    record: RecordedInput,
    state: ExecutionState,
) -> Result<ExecutionState, InputError> {
    expected.check_retry(Hold::from(record.execution))?;
    state.after(VerifiedExecution::Recorded)
}

#[test]
fn recovery_without_notices_retains_the_exact_input_once() {
    let (grant, mut owner) = reader();
    let empty = resolve(owner.read_changes(&grant, None)).unwrap();
    assert_eq!(empty.next(), cursor(0));
    assert!(empty.changes().is_empty());
    let print = recorded();
    let first = revision(print, 1, None);
    owner.changes.push(row(1, first.clone()));
    let page = resolve(owner.read_changes(&grant, Some(empty.next()))).unwrap();
    let [initial] = page.changes() else {
        panic!("expected the initial recording");
    };
    assert_eq!(initial.record.recorded_input(), None);
    assert_eq!(page.next(), cursor(1));
    let linked = revision(print, 2, Some(association(print.print)));
    owner.changes.push(row(2, linked.clone()));
    let late = resolve(owner.read_changes(&grant, Some(page.next()))).unwrap();
    let [update] = late.changes() else {
        panic!("expected the late revision");
    };
    assert_eq!(late.next(), cursor(2));
    assert!(!late.more());
    assert_eq!(update.record.print(), initial.record.print());
    assert_eq!(update.record.is_newer_than(&initial.record), Ok(true));
    let input = update.record.recorded_input().unwrap();
    assert_eq!(input.print, print.print);
    assert_eq!(input.revision.get(), 2);
    assert_eq!(input.execution, dispatch().execution);
    let expected = Hold::from(dispatch().execution);
    let mut other = expected;
    other.input.selection.plate = Plate::Numbered(2.try_into().unwrap());
    assert_eq!(
        retain(other, input, ExecutionState::AwaitingAssociation),
        Err(InputError::Conflict)
    );
    assert_eq!(
        retain(expected, input, ExecutionState::Released),
        Ok(ExecutionState::Printed)
    );
    let duplicate = resolve(owner.read_changes(&grant, Some(page.next()))).unwrap();
    assert_eq!(duplicate, late);
    assert_eq!(
        duplicate.changes()[0].record.is_newer_than(&linked),
        Ok(false)
    );
}

#[test]
fn feed_verifies_the_entire_bounded_page_before_advancing() {
    let (grant, mut owner) = reader();
    let print = recorded();
    let limit = u64::try_from(PAGE_LIMIT).unwrap();
    owner.changes = (1..=limit + 1)
        .map(|pos| {
            let print = RecordedPrint {
                print: id(u128::from(pos) + 100),
                ..print
            };
            row(pos, revision(print, 1, None))
        })
        .collect();
    let first = resolve(owner.read_changes(&grant, None)).unwrap();
    assert_eq!(first.changes().len(), PAGE_LIMIT);
    assert!(first.more());
    assert_eq!(first.next(), cursor(limit));
    let last = resolve(owner.read_changes(&grant, Some(first.next()))).unwrap();
    assert_eq!(last.next(), cursor(limit + 1));
    assert!(!last.more());
    let last_row = &mut owner.changes[PAGE_LIMIT];
    last_row.record_version = 2;
    assert_eq!(
        resolve(owner.read_changes(&grant, Some(first.next()))),
        Err(ReadError::UnsupportedRecordVersion(2))
    );
    owner.changes[PAGE_LIMIT].position += 1;
    assert_eq!(
        resolve(owner.read_changes(&grant, Some(first.next()))),
        Err(ReadError::InvalidHistory)
    );
}

#[test]
fn authorization_expiry_and_divergent_restore_are_not_empty_history() {
    let (grant, mut owner) = reader();
    let (foreign, _) = bind_projects_prints();
    owner.available = false;
    assert_eq!(
        resolve(owner.read_changes(&foreign, None)),
        Err(ReadError::Forbidden)
    );
    assert_eq!(
        resolve(owner.read_changes(&grant, None)),
        Err(ReadError::Unavailable)
    );
    owner.available = true;
    let at_origin = resolve(owner.read_changes(&grant, None)).unwrap().next();
    let obsolete = Cursor {
        version: 2,
        ..at_origin
    };
    assert_eq!(
        resolve(owner.read_changes(&grant, Some(obsolete))),
        Err(ReadError::UnsupportedCursorVersion(2))
    );
    let other_feed = Cursor {
        history: History {
            source: id(98),
            ..history()
        },
        ..at_origin
    };
    assert_eq!(
        resolve(owner.read_changes(&grant, Some(other_feed))),
        Err(ReadError::DifferentHistory)
    );
    let pruned = ReplayWindow {
        history: history(),
        floor: 1,
        tail: 1,
    };
    assert_eq!(
        ChangePage::from_committed(pruned, Some(at_origin), vec![]),
        Err(ReadError::CursorExpired)
    );
    let at_floor = ChangePage::from_committed(pruned, Some(cursor(1)), vec![]).unwrap();
    assert_eq!(at_floor.next(), cursor(1));
    owner.history.generation = id(99);
    // Even when the restored tail equals the old checkpoint, the cursor fails.
    assert_eq!(
        resolve(owner.read_changes(&grant, Some(at_origin))),
        Err(ReadError::DifferentHistory)
    );
}
