#[path = "support/dispatch.rs"]
mod fixture_data;
mod support;

use std::future::{Future, ready};
use std::pin::Pin;

use fixture_data::{dispatch, id};
use prism3d_contracts::host::identity_v1::ProfileId;
use prism3d_contracts::machines::MachineId;
use prism3d_contracts::machines::dispatch_v1::{
    AttemptId, AttemptMarker, AttemptStatus, DispatchBinding, DispatchHistory,
    DispatchStatusReader, DispatchStoreId, HistoryGeneration, InstructionId, JournalFacts,
    MachineBinding, MachineRevision, MachinesDispatchAccess, ProductionDispatchGrant,
    ProductionStoreId, StartOutcome, StatusError, VERSION, bind_production_dispatch,
};
use prism3d_contracts::projects::protected_input_v1::{ExecutionHold, Plate};
use support::resolve;

type Status<'a> =
    Pin<Box<dyn Future<Output = Result<Option<AttemptStatus>, StatusError>> + Send + 'a>>;

#[test]
fn published_lookup_is_exact_and_object_safe() {
    assert_eq!(VERSION, 1_u16);
    let _: for<'a> fn(
        &'a dyn DispatchStatusReader,
        &'a ProductionDispatchGrant,
        &'a DispatchBinding,
    ) -> Status<'a> = |reader, grant, binding| reader.status(grant, binding);
    let DispatchBinding {
        history,
        production,
        instruction,
        execution,
        target,
        confirmer,
    } = dispatch();
    let _: (ProductionStoreId, InstructionId, ExecutionHold, ProfileId) =
        (production, instruction, execution, confirmer);
    let DispatchHistory { store, generation } = history;
    let _: (DispatchStoreId, HistoryGeneration) = (store, generation);
    let MachineBinding { machine, revision } = target;
    let _: (MachineId, MachineRevision) = (machine, revision);
    let JournalFacts {
        claimed,
        expired,
        marker,
    } = marked();
    let _: (bool, bool, Option<AttemptMarker>) = (claimed, expired, marker);
    let AttemptMarker { id, outcome } = marker.unwrap();
    let _: (AttemptId, Option<StartOutcome>) = (id, outcome);
}

fn marker(status: AttemptStatus) -> Option<(AttemptId, Option<StartOutcome>)> {
    match status {
        AttemptStatus::Confirmed | AttemptStatus::Claimed | AttemptStatus::Expired => None,
        AttemptStatus::Uncertain { attempt } => Some((attempt, None)),
        AttemptStatus::Reconciled { attempt, outcome } => match outcome {
            StartOutcome::Started | StartOutcome::NotStarted => Some((attempt, Some(outcome))),
        },
    }
}

fn needs_review(error: StatusError) -> bool {
    match error {
        StatusError::HistoryChanged | StatusError::ReconciliationRequired => true,
        StatusError::Conflict | StatusError::Unavailable | StatusError::Forbidden => false,
    }
}

struct Journal {
    access: MachinesDispatchAccess,
    history: DispatchHistory,
    available: bool,
    covered: bool,
    row: Option<(DispatchBinding, JournalFacts)>,
}

impl Journal {
    fn lookup(
        &self,
        grant: &ProductionDispatchGrant,
        key: &DispatchBinding,
    ) -> Result<Option<AttemptStatus>, StatusError> {
        self.access.authorize(grant, key.production)?;
        if !self.available {
            return Err(StatusError::Unavailable);
        }
        key.check_history(self.history)?;
        if !self.covered {
            return Err(StatusError::ReconciliationRequired);
        }
        let Some((saved, facts)) = &self.row else {
            return Ok(None);
        };
        if saved.instruction != key.instruction {
            return Ok(None);
        }
        saved.check_lookup(key)?;
        facts.status().map(Some)
    }
}

impl DispatchStatusReader for Journal {
    fn status<'a>(
        &'a self,
        grant: &'a ProductionDispatchGrant,
        binding: &'a DispatchBinding,
    ) -> Status<'a> {
        Box::pin(ready(self.lookup(grant, binding)))
    }
}

fn journal() -> (ProductionDispatchGrant, Journal) {
    let key = dispatch();
    let (grant, access) = bind_production_dispatch(key.production);
    (
        grant,
        Journal {
            access,
            history: key.history,
            available: true,
            covered: true,
            row: None,
        },
    )
}

const UNUSED: JournalFacts = JournalFacts {
    claimed: false,
    expired: false,
    marker: None,
};

fn marked() -> JournalFacts {
    JournalFacts {
        claimed: true,
        expired: true,
        marker: Some(AttemptMarker {
            id: id(31),
            outcome: None,
        }),
    }
}

#[test]
fn prewire_states_have_no_marker_and_a_claim_is_required_for_one() {
    let key = dispatch();
    let (grant, mut owner) = journal();
    for (facts, state) in [
        (UNUSED, AttemptStatus::Confirmed),
        (
            JournalFacts {
                claimed: true,
                ..UNUSED
            },
            AttemptStatus::Claimed,
        ),
        (
            JournalFacts {
                expired: true,
                ..UNUSED
            },
            AttemptStatus::Expired,
        ),
    ] {
        owner.row = Some((key, facts));
        assert_eq!(resolve(owner.status(&grant, &key)), Ok(Some(state)));
        assert_eq!(marker(state), None);
    }
    owner.row = Some((
        key,
        JournalFacts {
            claimed: false,
            ..marked()
        },
    ));
    assert_eq!(
        resolve(owner.status(&grant, &key)),
        Err(StatusError::ReconciliationRequired)
    );
}

#[test]
fn expired_markers_still_report_the_same_uncertain_or_reconciled_attempt() {
    let key = dispatch();
    let (grant, mut owner) = journal();
    let attempt = id(31);
    let facts = marked();
    owner.row = Some((key, facts));
    let port: &dyn DispatchStatusReader = &owner;
    for _ in 0..2 {
        let recovered = resolve(port.status(&grant, &key)).unwrap().unwrap();
        assert_eq!(recovered, AttemptStatus::Uncertain { attempt });
        assert_eq!(marker(recovered), Some((attempt, None)));
    }
    for outcome in [StartOutcome::Started, StartOutcome::NotStarted] {
        let resolved = AttemptMarker {
            id: attempt,
            outcome: Some(outcome),
        };
        owner.row = Some((
            key,
            JournalFacts {
                marker: Some(resolved),
                ..facts
            },
        ));
        let recovered = resolve(owner.status(&grant, &key)).unwrap().unwrap();
        assert_eq!(marker(recovered), Some((attempt, Some(outcome))));
    }
}

#[test]
fn trusted_absence_is_neither_outage_nor_an_uncovered_history() {
    let key = dispatch();
    let (grant, mut owner) = journal();
    let (foreign, _) = bind_production_dispatch(key.production);
    owner.available = false;
    assert_eq!(
        resolve(owner.status(&foreign, &key)),
        Err(StatusError::Forbidden)
    );
    assert_eq!(
        resolve(owner.status(&grant, &key)),
        Err(StatusError::Unavailable)
    );
    let wrong_store = DispatchBinding {
        production: id(42),
        ..key
    };
    assert_eq!(
        resolve(owner.status(&grant, &wrong_store)),
        Err(StatusError::Forbidden)
    );
    owner.available = true;
    assert_eq!(resolve(owner.status(&grant, &key)), Ok(None));
    owner.covered = false;
    let gap = resolve(owner.status(&grant, &key)).unwrap_err();
    assert_eq!(gap, StatusError::ReconciliationRequired);
    assert!(needs_review(gap));
    owner.history.generation = id(43);
    owner.covered = true;
    let divergent = resolve(owner.status(&grant, &key)).unwrap_err();
    assert_eq!(divergent, StatusError::HistoryChanged);
    assert!(needs_review(divergent));
    let fresh_key = DispatchBinding {
        history: owner.history,
        ..key
    };
    owner.row = Some((key, marked()));
    // Rewriting the query's generation cannot bless the old journal entry.
    assert_eq!(
        resolve(owner.status(&grant, &fresh_key)),
        Err(StatusError::HistoryChanged)
    );
}

#[test]
fn a_same_instruction_lookup_cannot_retarget_the_saved_attempt() {
    let key = dispatch();
    let (grant, mut owner) = journal();
    owner.row = Some((key, marked()));
    let mut wrong_plate = key;
    wrong_plate.execution.input.selection.plate = Plate::Loose;
    let mut wrong_original = key;
    wrong_original.execution.input.original.id = id(41); // Same hash, wrong reference.
    let mut wrong_execution = key;
    wrong_execution.execution.execution = id(41);
    let mut wrong_request = key;
    wrong_request.execution.request = id(41);
    let mut wrong_machine = key;
    wrong_machine.target.machine = id(41);
    let mut wrong_revision = key;
    wrong_revision.target.revision = id(41);
    let mut wrong_confirmer = key;
    wrong_confirmer.confirmer = id(41);
    let mut wrong_projects_history = key;
    wrong_projects_history.execution.input.history.generation = id(41);
    for wrong in [
        wrong_plate,
        wrong_original,
        wrong_execution,
        wrong_request,
        wrong_machine,
        wrong_revision,
        wrong_confirmer,
        wrong_projects_history,
    ] {
        assert_eq!(
            resolve(owner.status(&grant, &wrong)),
            Err(StatusError::Conflict)
        );
    }
    let mut foreign = key;
    foreign.history.store = id(42);
    assert_eq!(
        resolve(owner.status(&grant, &foreign)),
        Err(StatusError::HistoryChanged)
    );
}
