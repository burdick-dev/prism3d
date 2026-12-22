mod support;

use std::future::ready;
use std::num::{NonZeroU32, NonZeroU64};

use prism3d_contracts::host::identity_v1::{Caller, ProfileId};
use prism3d_contracts::machines::JobId;
use prism3d_contracts::projects::protected_input_v1::{
    ArtifactId, AssociationGrant, BoundInput, ByteCount, ExecutionHold, ExecutionId,
    ExecutionState, Hold, HoldId, HoldStatus, InputError, InputFormat, InputSelection, Operation,
    Original, OriginalId, OriginalReader, Plate, Preparation, Prepared, ProductionInputGrant,
    ProductionRecoveryGrant, ProjectId, ProjectsAccess, ProjectsHistory, ProtectedInput,
    RecordedInput, RequestId, RequestState, RestoreGeneration, Retention, RevisionId, Sha256Digest,
    Source, StoreId, VERSION, VerifiedExecution, bind_projects_input,
};
use uuid::Uuid;

use support::resolve;

fn selected() -> BoundInput {
    BoundInput {
        history: ProjectsHistory {
            store: Uuid::from_u128(1).into(),
            generation: Uuid::from_u128(2).into(),
        },
        submitter: Uuid::from_u128(3).into(),
        selection: InputSelection {
            source: Source::Revision {
                project: Uuid::from_u128(4).into(),
                revision: Uuid::from_u128(5).into(),
            },
            plate: Plate::Numbered(NonZeroU32::new(7).unwrap()),
        },
        original: Original {
            id: Uuid::from_u128(6).into(),
            digest: Sha256Digest([17; 32]),
            size: ByteCount(NonZeroU64::new(4096).unwrap()),
            format: InputFormat::Sliced3mf,
        },
    }
}

fn execution() -> ExecutionHold {
    ExecutionHold {
        request: Uuid::from_u128(15).into(),
        execution: Uuid::from_u128(20).into(),
        input: selected(),
    }
}

fn check_selection_v1(input: BoundInput) {
    let BoundInput {
        history,
        submitter,
        selection,
        original,
    } = input;
    let ProjectsHistory { store, generation } = history;
    let _: (StoreId, RestoreGeneration, ProfileId) = (store, generation, submitter);
    let InputSelection { source, plate } = selection;
    match source {
        Source::Artifact(artifact) => {
            let _: ArtifactId = artifact;
        }
        Source::Revision { project, revision } => {
            let _: (ProjectId, RevisionId) = (project, revision);
        }
    }
    match plate {
        Plate::Loose => {}
        Plate::Numbered(number) => {
            let _: NonZeroU32 = number;
        }
    }
    let Original {
        id,
        digest,
        size,
        format,
    } = original;
    let _: OriginalId = id;
    let Sha256Digest(bytes) = digest;
    let ByteCount(length) = size;
    let _: ([u8; 32], NonZeroU64) = (bytes, length);
    assert_eq!(
        match format {
            InputFormat::Gcode | InputFormat::Bgcode => "loose",
            InputFormat::Sliced3mf => "package",
        },
        "package"
    );
}

#[test]
fn an_external_client_pins_the_exact_v1_binding() {
    assert_eq!(VERSION, 1_u16);
    let RecordedInput {
        print,
        revision,
        execution,
    } = RecordedInput {
        print: Uuid::from_u128(31).into(),
        revision: NonZeroU64::MIN,
        execution: execution(),
    };
    let _: (JobId, NonZeroU64) = (print, revision);
    let ExecutionHold {
        request,
        execution: id,
        input,
    } = execution;
    let _: (RequestId, ExecutionId) = (request, id);
    let Hold { id, input: bound } = Hold::from(execution);
    match id {
        HoldId::Request(request) => {
            let _: RequestId = request;
        }
        HoldId::Execution { request, execution } => {
            let _: (RequestId, ExecutionId) = (request, execution);
        }
    }
    assert_eq!(bound, input);
    check_selection_v1(input);
}

#[test]
fn inspected_formats_keep_loose_files_and_numbered_packages_distinct() {
    let package = selected();
    let no_plate = InputSelection {
        plate: Plate::Loose,
        ..package.selection
    };
    assert_eq!(package.check_selection(), Ok(()));
    assert_eq!(
        BoundInput {
            selection: no_plate,
            ..package
        }
        .check_selection(),
        Err(InputError::UnsupportedInput)
    );
    for format in [InputFormat::Gcode, InputFormat::Bgcode] {
        let original = Original {
            format,
            ..package.original
        };
        let numbered = BoundInput {
            original,
            ..package
        };
        assert_eq!(
            numbered.check_selection(),
            Err(InputError::UnsupportedInput)
        );
        assert_eq!(
            BoundInput {
                selection: no_plate,
                ..numbered
            }
            .check_selection(),
            Ok(())
        );
    }
}

#[test]
fn a_lost_receipt_reuses_the_exact_binding_not_just_the_digest_or_ids() {
    let saved = Hold::from(execution());
    let BoundInput {
        selection,
        original,
        ..
    } = saved.input;
    assert_eq!(saved.check_retry(saved), Ok(()));
    for wrong in [
        BoundInput {
            submitter: Uuid::from_u128(108).into(),
            ..saved.input
        },
        BoundInput {
            selection: InputSelection {
                source: Source::Artifact(Uuid::from_u128(4).into()),
                ..selection
            },
            ..saved.input
        },
        BoundInput {
            selection: InputSelection {
                plate: Plate::Numbered(NonZeroU32::MIN),
                ..selection
            },
            ..saved.input
        },
        BoundInput {
            original: Original {
                id: Uuid::from_u128(16).into(),
                ..original
            },
            ..saved.input
        },
        BoundInput {
            original: Original {
                digest: Sha256Digest([18; 32]),
                ..original
            },
            ..saved.input
        },
        BoundInput {
            original: Original {
                size: ByteCount(NonZeroU64::MIN),
                ..original
            },
            ..saved.input
        },
        BoundInput {
            original: Original {
                format: InputFormat::Bgcode,
                ..original
            },
            ..saved.input
        },
    ] {
        assert_eq!(
            saved.check_retry(Hold {
                input: wrong,
                ..saved
            }),
            Err(InputError::Conflict)
        );
    }
    let request = Hold {
        id: HoldId::Request(execution().request),
        ..saved
    };
    assert_eq!(saved.check_retry(request), Err(InputError::Conflict));
}

#[test]
fn release_registrations_have_separate_scopes() {
    let (input, recovery, association, owner) = bind_projects_input();
    let (foreign_input, foreign_recovery, foreign_association, _) = bind_projects_input();
    assert_eq!(owner.input(&input), Ok(()));
    assert_eq!(owner.recovery(&recovery), Ok(()));
    assert_eq!(owner.association(&association), Ok(()));
    assert_eq!(owner.input(&foreign_input), Err(InputError::Forbidden));
    assert_eq!(
        owner.recovery(&foreign_recovery),
        Err(InputError::Forbidden)
    );
    assert_eq!(
        owner.association(&foreign_association),
        Err(InputError::Forbidden)
    );
}

#[test]
fn v1_failure_and_status_variants_are_exhaustive() {
    let Preparation {
        input,
        request,
        execution,
    } = Preparation {
        input: selected(),
        request: execution().request,
        execution: Some(execution().execution),
    };
    let _: (BoundInput, RequestId, Option<ExecutionId>) = (input, request, execution);
    let Prepared { request, execution } = Prepared {
        request: RequestState::Pending,
        execution: None,
    };
    let _: Option<ExecutionState> = execution;
    assert!(!released(HoldStatus::Request(request)));
    assert!(released(HoldStatus::Execution(ExecutionState::Released)));
    let failure = match InputError::HistoryChanged {
        InputError::HistoryChanged => "reconcile",
        InputError::Conflict
        | InputError::OriginalUnverified
        | InputError::InputMissing
        | InputError::Forbidden
        | InputError::UnsupportedInput
        | InputError::Unavailable => "stop",
    };
    assert_eq!(failure, "reconcile");
}

#[test]
fn a_request_and_each_execution_protect_the_same_input_independently() {
    let binding = execution();
    let first = Preparation {
        input: binding.input,
        request: binding.request,
        execution: Some(binding.execution),
    };
    let request_only = Preparation {
        execution: None,
        ..first
    };
    let later = Preparation {
        execution: Some(Uuid::from_u128(21).into()),
        ..first
    };
    assert_eq!(request_only.request_hold(), first.request_hold());
    assert_eq!(later.request_hold(), first.request_hold());
    assert_eq!(request_only.execution_hold(), None);
    assert_eq!(first.execution_hold(), Some(binding));
    let later_hold = later.execution_hold().unwrap();
    assert_eq!(later_hold.request, binding.request);
    assert_eq!(later_hold.input, binding.input);
    assert_ne!(later_hold.execution, binding.execution);
    assert_ne!(first.request_hold(), Hold::from(binding));
}

fn released(status: HoldStatus) -> bool {
    match status {
        HoldStatus::Request(RequestState::Released)
        | HoldStatus::Execution(ExecutionState::Released) => true,
        HoldStatus::Request(RequestState::Pending)
        | HoldStatus::Execution(
            ExecutionState::Pending
            | ExecutionState::Live
            | ExecutionState::Uncertain
            | ExecutionState::AwaitingAssociation
            | ExecutionState::Printed,
        ) => false,
    }
}

struct Fixture {
    access: ProjectsAccess,
    history: ProjectsHistory,
    reachable: bool,
    held: Option<Hold>,
}

impl Fixture {
    fn lookup(
        &self,
        grant: &ProductionRecoveryGrant,
        hold: Hold,
    ) -> Result<Option<HoldStatus>, InputError> {
        self.access.recovery(grant)?;
        if !self.reachable {
            return Err(InputError::Unavailable);
        }
        hold.input.check_history(self.history)?;
        let Some(saved) = self.held else {
            return Ok(None);
        };
        saved.check_retry(hold)?;
        Ok(Some(HoldStatus::Execution(ExecutionState::Uncertain)))
    }
}

impl Retention for Fixture {
    fn status<'a>(
        &'a self,
        grant: &'a ProductionRecoveryGrant,
        hold: Hold,
    ) -> Operation<'a, Option<HoldStatus>> {
        Box::pin(ready(self.lookup(grant, hold)))
    }

    fn reconcile<'a>(
        &'a self,
        grant: &'a ProductionRecoveryGrant,
        hold: Hold,
    ) -> Operation<'a, HoldStatus> {
        Box::pin(ready(
            self.lookup(grant, hold)
                .and_then(|status| status.ok_or(InputError::InputMissing)),
        ))
    }

    fn retain_recorded<'a>(
        &'a self,
        grant: &'a AssociationGrant,
        _association: RecordedInput,
    ) -> Operation<'a, ExecutionState> {
        Box::pin(ready(
            self.access
                .association(grant)
                .and(Err(InputError::Unavailable)),
        ))
    }
}

#[test]
fn published_input_port_is_object_safe_and_does_not_take_recovery_proof() {
    type NewInput<'a> = (&'a dyn ProtectedInput, &'a ProductionInputGrant, &'a Caller);
    let _: for<'a> fn(NewInput<'a>, InputSelection) -> Operation<'a, BoundInput> =
        |(port, grant, actor), target| port.resolve(grant, actor, target);
    let _: for<'a> fn(NewInput<'a>, Preparation) -> Operation<'a, Prepared> =
        |(port, grant, actor), preparation| port.prepare(grant, actor, preparation);
    let _: for<'a> fn(NewInput<'a>, ExecutionHold) -> Operation<'a, ()> =
        |(port, grant, actor), execution| port.check(grant, actor, execution);
    let _: for<'a> fn(NewInput<'a>, ExecutionHold) -> Operation<'a, Box<dyn OriginalReader>> =
        |(port, grant, actor), execution| port.open_original(grant, actor, execution);
    let _: for<'a> fn(NewInput<'a>, ExecutionHold) -> Operation<'a, ExecutionState> =
        |(port, grant, actor), execution| port.protect_execution(grant, actor, execution);
    let _: for<'a> fn(&'a mut dyn OriginalReader, &'a mut [u8]) -> Operation<'a, usize> =
        |reader, buffer| reader.read(buffer);
}

#[test]
fn lost_receipt_outage_and_divergent_restore_do_not_invent_safe_absence() {
    let (_, grant, _, access) = bind_projects_input();
    let (_, foreign, _, _) = bind_projects_input();
    let hold = Hold::from(execution());
    let mut owner = Fixture {
        access,
        history: hold.input.history,
        reachable: false,
        held: Some(hold),
    };
    assert_eq!(
        resolve(owner.status(&foreign, hold)),
        Err(InputError::Forbidden)
    );
    assert_eq!(
        resolve(owner.status(&grant, hold)),
        Err(InputError::Unavailable)
    );
    owner.reachable = true;
    let recovery: &dyn Retention = &owner;
    assert_eq!(
        resolve(recovery.status(&grant, hold)),
        Ok(Some(HoldStatus::Execution(ExecutionState::Uncertain)))
    );
    owner.held = None;
    owner.history.generation = Uuid::from_u128(99).into();
    assert_eq!(
        resolve(owner.status(&grant, hold)),
        Err(InputError::HistoryChanged)
    );
    let current = Hold {
        input: BoundInput {
            history: owner.history,
            ..hold.input
        },
        ..hold
    };
    assert_eq!(resolve(owner.status(&grant, current)), Ok(None));
}

#[test]
fn a_late_verified_record_wins_either_order_and_cannot_rearm_execution() {
    use ExecutionState as State;
    use VerifiedExecution as Fact;

    let live = State::Pending.after(Fact::Protect).unwrap();
    let uncertain = live.after(Fact::PossibleStart).unwrap();
    assert_eq!(uncertain, State::Uncertain);
    assert_eq!(uncertain.after(Fact::Protect), Err(InputError::Conflict));
    let awaiting = uncertain.after(Fact::AssociationPending).unwrap();
    assert_eq!(awaiting, State::AwaitingAssociation);
    let release_first = awaiting.after(Fact::ClosedWithoutPrint).unwrap();
    let record_first = awaiting.after(Fact::Recorded).unwrap();
    assert_eq!(release_first, State::Released);
    assert_eq!(
        release_first.after(Fact::Protect),
        Err(InputError::Conflict)
    );
    assert_eq!(release_first.after(Fact::Recorded), Ok(State::Printed));
    assert_eq!(
        record_first.after(Fact::ClosedWithoutPrint),
        Ok(State::Printed)
    );
    assert_eq!(record_first.after(Fact::Recorded), Ok(State::Printed));
    assert_eq!(record_first.after(Fact::Protect), Err(InputError::Conflict));
}
