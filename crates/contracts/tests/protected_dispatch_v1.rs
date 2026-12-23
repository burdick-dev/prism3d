#[path = "support/dispatch.rs"]
mod fixture;
mod support;

use std::num::NonZeroU32;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use fixture::{dispatch, id};
use prism3d_contracts::host::identity_v1::{Caller, bind_caller_audience};
use prism3d_contracts::host::production_access_v1::RecordedSubmitter;
use prism3d_contracts::machines::dispatch_v1::{AttemptStatus, DispatchHistory};
use prism3d_contracts::machines::protected_dispatch_v1::{
    self as machines, BedAnswer, BedReview, ExistingStart, FinalStartFence, JournalLookup,
    LiveConfirmation, MachinesStartAccess, Operation, PlateAdvisory, ProtectedDispatch, SealPlan,
    StartDisposition, StartError, TransferTarget, VerifiedTransfer, bind_preparation, bind_seal,
    bind_start, recheck,
};
use prism3d_contracts::production::dispatch_v1::{
    self as production, Capability, ConfirmedDispatch, JournalError, ReservationVersion, U1Mapping,
    U1Surface, bind_machines_reservation, bind_projects_closure,
};
use prism3d_contracts::projects::protected_input_v1::{InputFormat, Plate, Source};
use support::resolve;

fn instruction() -> ConfirmedDispatch {
    let mut binding = dispatch();
    binding.confirmer = binding.execution.input.submitter;
    binding.execution.input.selection.source = Source::Artifact(id(14));
    binding.execution.input.selection.plate = Plate::Loose;
    binding.execution.input.original.format = InputFormat::Gcode;
    ConfirmedDispatch {
        binding,
        submitter: RecordedSubmitter {
            profile: binding.confirmer,
            revision: id(39),
        },
        reservation: ReservationVersion {
            history: id(16),
            revision: id(17),
        },
        capability: Capability::Fdm,
        transfer: id(18),
        review: id(19),
        bed_revision: id(20),
        mapping: U1Mapping {
            tool: 0,
            nozzle_microns: NonZeroU32::new(400).unwrap(),
            material: "PLA".to_owned(),
            surface: U1Surface::TexturedPei,
        },
    }
}

fn caller() -> Caller {
    bind_caller_audience().0.issue(())
}

#[test]
fn review_is_tied_to_the_reported_machine_and_surface_not_the_advisory() {
    let instruction = instruction();
    let target = TransferTarget {
        production: instruction.binding.production,
        reservation: instruction.reservation,
        execution: instruction.binding.execution,
        target: instruction.binding.target,
    };
    let review = BedReview {
        id: instruction.review,
        revision: instruction.bed_revision,
        transfer: VerifiedTransfer {
            binding: target,
            id: instruction.transfer,
        },
        operator: instruction.binding.confirmer,
        mapping: instruction.mapping,
        advisory: Some(PlateAdvisory::Unavailable),
    };
    assert_eq!(machines::VERSION, 1);
    assert_eq!(production::VERSION, 1);
    assert_eq!(
        review.check_answer(BedAnswer::NotClear),
        Err(StartError::NotReady)
    );
    assert_eq!(
        review.check_answer(BedAnswer::Clear {
            machine: id(556),
            installed: U1Surface::TexturedPei,
        }),
        Err(StartError::NotReady)
    );
    assert_eq!(
        review.check_answer(BedAnswer::Clear {
            machine: target.target.machine,
            installed: U1Surface::SmoothPei,
        }),
        Err(StartError::NotReady)
    );
    assert_eq!(
        review.check_answer(BedAnswer::Clear {
            machine: target.target.machine,
            installed: U1Surface::TexturedPei,
        }),
        Ok(())
    );
}

#[test]
fn confirmation_checks_registration_store_and_the_entire_payload() {
    let instruction = instruction();
    let caller = caller();
    let now = Instant::now();
    let (issuer, access) = bind_start(instruction.store());
    let (_, foreign) = bind_start(instruction.store());
    let proof = issuer
        .issue(&caller, instruction.clone(), now, now, now)
        .unwrap();
    assert_eq!(
        access.verify(&proof, &instruction).unwrap().instruction(),
        &instruction
    );
    assert_eq!(
        foreign.verify(&proof, &instruction).err(),
        Some(StartError::Forbidden)
    );
    let mut changed = instruction.clone();
    changed.mapping.tool = 1;
    assert_eq!(
        access.verify(&proof, &changed).err(),
        Some(StartError::Conflict)
    );
    changed = instruction;
    changed.submitter.revision = id(44);
    assert_eq!(
        access.verify(&proof, &changed).err(),
        Some(StartError::Conflict)
    );
    changed.binding.production = id(100);
    assert!(matches!(
        issuer.issue(&caller, changed, now, now, now),
        Err(StartError::Forbidden)
    ));
}

#[test]
fn confirmation_cannot_act_for_a_different_submitter_or_a_new_format() {
    let mut instruction = instruction();
    let caller = caller();
    let now = Instant::now();
    let (issuer, _) = bind_start(instruction.store());
    let submitter = instruction.binding.confirmer;
    instruction.binding.confirmer = id(123);
    assert!(matches!(
        issuer.issue(&caller, instruction.clone(), now, now, now),
        Err(StartError::Forbidden)
    ));
    instruction.binding.confirmer = submitter;
    instruction.submitter.profile = id(123);
    assert!(matches!(
        issuer.issue(&caller, instruction.clone(), now, now, now),
        Err(StartError::Forbidden)
    ));
    instruction.submitter.profile = submitter;
    instruction.binding.execution.input.original.format = InputFormat::Bgcode;
    assert!(matches!(
        issuer.issue(&caller, instruction.clone(), now, now, now),
        Err(StartError::NotReady)
    ));
    instruction.binding.execution.input.original.format = InputFormat::Gcode;
    instruction.binding.execution.input.selection.plate = Plate::Numbered(NonZeroU32::MIN);
    assert!(matches!(
        issuer.issue(&caller, instruction, now, now, now),
        Err(StartError::NotReady)
    ));
}

#[test]
fn expiry_uses_the_earlier_deadline_from_operator_actions() {
    let instruction = instruction();
    let caller = caller();
    let (issuer, access) = bind_start(instruction.store());
    let review = Instant::now();
    let request = review + Duration::from_secs(110);
    let pending = issuer
        .issue(&caller, instruction.clone(), review, request, request)
        .unwrap();
    let proof = access.verify(&pending, &instruction).unwrap();
    assert_eq!(proof.check_live(review), Err(StartError::Expired));
    assert_eq!(proof.check_live(review + Duration::from_secs(119)), Ok(()));
    assert_eq!(
        proof.check_live(review + Duration::from_secs(120)),
        Err(StartError::Expired)
    );
    let pending = issuer
        .issue(&caller, instruction.clone(), review, review, review)
        .unwrap();
    let proof = access.verify(&pending, &instruction).unwrap();
    assert_eq!(
        proof.check_live(review + Duration::from_secs(30)),
        Err(StartError::Expired)
    );
    assert!(matches!(
        issuer.issue(&caller, instruction, request, review, request),
        Err(StartError::Expired)
    ));
}

struct Checks {
    grant: Result<Instant, StartError>,
    reservation: Result<(), StartError>,
    machine: Result<Instant, StartError>,
    bed: Result<(), StartError>,
    now: Instant,
}

impl FinalStartFence for Checks {
    fn grant<'a>(&'a mut self, _: &'a Caller, _: &'a ConfirmedDispatch) -> Operation<'a, Instant> {
        Box::pin(std::future::ready(self.grant))
    }

    fn reservation<'a>(&'a mut self, _: &'a ConfirmedDispatch) -> Operation<'a, ()> {
        Box::pin(std::future::ready(self.reservation))
    }

    fn machine<'a>(&'a mut self, _: &'a ConfirmedDispatch) -> Operation<'a, Instant> {
        Box::pin(std::future::ready(self.machine))
    }

    fn review<'a>(&'a mut self, _: &'a ConfirmedDispatch) -> Operation<'a, ()> {
        Box::pin(std::future::ready(self.bed))
    }

    fn now(&self) -> Instant {
        self.now
    }
}

#[test]
fn multiple_invalidations_fail_in_authoritative_order_before_a_marker() {
    let instruction = instruction();
    let (issuer, access) = bind_start(instruction.store());
    let caller = caller();
    let now = Instant::now();
    let later = now + Duration::from_secs(60);
    let pending = issuer
        .issue(&caller, instruction.clone(), now, now, now)
        .unwrap();
    let proof = access.verify(&pending, &instruction).unwrap();
    let mut checks = Checks {
        grant: Err(StartError::Forbidden),
        reservation: Err(StartError::Conflict),
        machine: Err(StartError::Unavailable),
        bed: Err(StartError::NotReady),
        now,
    };
    assert_eq!(
        resolve(recheck(&mut checks, &proof)),
        Err(StartError::Forbidden)
    );
    checks.grant = Ok(later);
    assert_eq!(
        resolve(recheck(&mut checks, &proof)),
        Err(StartError::Conflict)
    );
    checks.reservation = Ok(());
    assert_eq!(
        resolve(recheck(&mut checks, &proof)),
        Err(StartError::Unavailable)
    );
    checks.machine = Ok(later);
    assert_eq!(
        resolve(recheck(&mut checks, &proof)),
        Err(StartError::NotReady)
    );
    checks.bed = Ok(());
    let deadline = resolve(recheck(&mut checks, &proof)).unwrap();
    let expires = now + Duration::from_secs(30);
    assert_eq!(deadline.check_live(expires), Err(StartError::Expired));
    checks.now = expires;
    assert_eq!(
        resolve(recheck(&mut checks, &proof)),
        Err(StartError::Expired)
    );
}

#[test]
fn an_earlier_credential_or_live_probe_deadline_cannot_be_extended_by_waiting() {
    let instruction = instruction();
    let (issuer, access) = bind_start(instruction.store());
    let caller = caller();
    let now = Instant::now();
    let early = now + Duration::from_secs(5);
    let late = now + Duration::from_secs(10);
    let pending = issuer
        .issue(&caller, instruction.clone(), now, now, now)
        .unwrap();
    let proof = access.verify(&pending, &instruction).unwrap();
    let mut checks = Checks {
        grant: Ok(early),
        reservation: Ok(()),
        machine: Ok(late),
        bed: Ok(()),
        now,
    };
    for (grant, machine) in [(early, late), (late, early)] {
        checks.grant = Ok(grant);
        checks.machine = Ok(machine);
        let deadline = resolve(recheck(&mut checks, &proof)).unwrap();
        assert_eq!(deadline.check_live(now), Ok(()));
        assert_eq!(deadline.check_live(early), Err(StartError::Expired));
    }
    checks.now = early;
    assert_eq!(
        resolve(recheck(&mut checks, &proof)),
        Err(StartError::Expired)
    );
}

#[test]
fn committed_attempt_with_lost_reply_never_becomes_another_candidate() {
    let instruction = instruction();
    let history = instruction.binding.history;
    let marker = AttemptStatus::Uncertain { attempt: id(100) };
    let exact = || {
        JournalLookup::Existing(ExistingStart {
            instruction: &instruction,
            status: marker,
        })
    };
    assert_eq!(
        exact().classify(history, &instruction),
        Ok(StartDisposition::Status(marker))
    );
    let mut retry = instruction.clone();
    retry.mapping.tool = 2;
    assert_eq!(exact().classify(history, &retry), Err(StartError::Conflict));
    retry.binding.instruction = id(101);
    assert_eq!(
        JournalLookup::ExecutionOccupied.classify(history, &retry),
        Err(StartError::Conflict)
    );
    assert_eq!(
        JournalLookup::Unverifiable.classify(history, &retry),
        Err(StartError::ReconciliationRequired)
    );
    let rolled_back = DispatchHistory {
        generation: id(102),
        ..history
    };
    assert_eq!(
        JournalLookup::VerifiedUnused.classify(rolled_back, &retry),
        Err(StartError::ReconciliationRequired)
    );
    assert_eq!(
        JournalLookup::VerifiedUnused.classify(history, &instruction),
        Ok(StartDisposition::Candidate)
    );
}

struct FixtureJournal {
    checks: Checks,
    marked: Option<ConfirmedDispatch>,
}

struct FixtureMachines {
    journal: Mutex<FixtureJournal>,
    access: MachinesStartAccess,
}

impl ProtectedDispatch for FixtureMachines {
    fn start<'a>(
        &'a self,
        confirmation: LiveConfirmation<'a>,
        instruction: &'a ConfirmedDispatch,
    ) -> Operation<'a, AttemptStatus> {
        let checked = || {
            let proof = self.access.verify(&confirmation, instruction)?;
            let mut journal = self.journal.lock().unwrap();
            let marker = AttemptStatus::Uncertain { attempt: id(85) };
            if let Some(previous) = &journal.marked {
                let lookup = JournalLookup::Existing(ExistingStart {
                    instruction: previous,
                    status: marker,
                });
                return match lookup.classify(instruction.binding.history, instruction)? {
                    StartDisposition::Status(status) => Ok(status),
                    StartDisposition::Candidate => unreachable!("a marker is not a candidate"),
                };
            }
            let deadline = resolve(recheck(&mut journal.checks, &proof))?;
            deadline.check_live(journal.checks.now)?;
            // Model a committed marker with no acknowledgement. No transport.
            journal.marked = Some(instruction.clone());
            Ok(marker)
        };
        Box::pin(std::future::ready(checked()))
    }
}

#[test]
fn revocation_on_either_side_of_the_writer_fence_cannot_start_twice() {
    let instruction = instruction();
    let (issuer, access) = bind_start(instruction.store());
    let now = Instant::now();
    let later = now + Duration::from_secs(2);
    let caller = caller();
    let adapter = FixtureMachines {
        journal: Mutex::new(FixtureJournal {
            checks: Checks {
                grant: Err(StartError::Forbidden),
                reservation: Ok(()),
                machine: Ok(later),
                bed: Ok(()),
                now,
            },
            marked: None,
        }),
        access,
    };
    let invoke = |port: &dyn ProtectedDispatch| {
        let proof = issuer
            .issue(&caller, instruction.clone(), now, now, now)
            .unwrap();
        resolve(port.start(proof, &instruction))
    };

    // These are the two serialized writer orders, without relying on a
    // scheduler race. Issuing the same proof again deliberately models
    // duplicate delivery without trusting Production to enforce single use.
    assert_eq!(invoke(&adapter), Err(StartError::Forbidden));
    assert_eq!(adapter.journal.lock().unwrap().marked, None);
    adapter.journal.lock().unwrap().checks.grant = Ok(later);
    let marker = AttemptStatus::Uncertain { attempt: id(85) };
    assert_eq!(invoke(&adapter), Ok(marker));
    adapter.journal.lock().unwrap().checks.grant = Err(StartError::Forbidden);
    assert_eq!(invoke(&adapter), Ok(marker));
    assert_eq!(adapter.journal.lock().unwrap().marked, Some(instruction));
}

#[test]
fn cancellation_does_not_seal_a_pending_commit_or_erase_its_later_marker() {
    let instruction = instruction();
    let history = instruction.binding.history;
    // The request is gone, not the database operation. Keep the writer
    // fenced and any attempt quarantined until that operation is resolved.
    assert_eq!(
        JournalLookup::Unverifiable.classify(history, &instruction),
        Err(StartError::ReconciliationRequired)
    );
    let attempt = id(85);
    let statuses = [
        (AttemptStatus::Expired, SealPlan::CommitUnusedSeal),
        (
            AttemptStatus::Uncertain { attempt },
            SealPlan::PreserveAttempt(attempt),
        ),
    ];
    for (status, result) in statuses {
        let lookup = JournalLookup::Existing(ExistingStart {
            instruction: &instruction,
            status,
        });
        assert_eq!(
            lookup.classify(history, &instruction).map(SealPlan::from),
            Ok(result)
        );
    }
    assert_eq!(
        JournalLookup::VerifiedUnused
            .classify(history, &instruction)
            .map(SealPlan::from),
        Ok(SealPlan::CommitUnusedSeal)
    );
}

#[test]
fn preparation_reservation_and_closure_are_scoped_to_the_registered_store() {
    let instruction = instruction();
    let store = instruction.store();
    let (grant, access) = bind_preparation(store);
    let (foreign, _) = bind_preparation(store);
    let mut target = TransferTarget {
        production: store,
        reservation: instruction.reservation,
        execution: instruction.binding.execution,
        target: instruction.binding.target,
    };
    assert_eq!(access.verify(&grant, target), Ok(()));
    assert_eq!(access.verify(&foreign, target), Err(StartError::Forbidden));
    target.production = id(100);
    assert_eq!(access.verify(&grant, target), Err(StartError::Forbidden));

    let (grant, access) = bind_machines_reservation(store);
    let (foreign, _) = bind_machines_reservation(store);
    assert_eq!(access.authorize(&grant, store), Ok(()));
    assert_eq!(
        access.authorize(&foreign, store),
        Err(JournalError::Forbidden)
    );
    assert_eq!(
        access.authorize(&grant, id(100)),
        Err(JournalError::Forbidden)
    );

    let (grant, access) = bind_projects_closure(store);
    let (foreign, _) = bind_projects_closure(store);
    assert_eq!(access.authorize(&grant, store), Ok(()));
    assert_eq!(
        access.authorize(&foreign, store),
        Err(JournalError::Forbidden)
    );

    let (grant, access) = bind_seal(store);
    let (foreign, _) = bind_seal(store);
    assert_eq!(access.authorize(&grant, store), Ok(()));
    assert_eq!(
        access.authorize(&foreign, store),
        Err(StartError::Forbidden)
    );
    assert_eq!(
        access.authorize(&grant, id(100)),
        Err(StartError::Forbidden)
    );
}
