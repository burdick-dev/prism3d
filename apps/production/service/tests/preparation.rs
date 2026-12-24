mod support;

use std::num::NonZeroU64;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use prism3d_contracts::host::identity_v1::{Caller, ProfileId, bind_caller_audience};
use prism3d_contracts::projects::protected_input_v1::{
    BoundInput, ByteCount, Hold, HoldStatus, HoldStatusReader, InputError, InputFormat,
    InputPreparation, InputSelection, Operation, Original, Plate, Preparation, Prepared,
    ProductionInputGrant, ProductionRecoveryGrant, ProjectsAccess, ProjectsHistory, RequestState,
    Sha256Digest, Source, bind_projects_input,
};
use production_service::{PreparationError, RequestInputRecovery};
use tokio::sync::{Barrier, Notify};
use uuid::Uuid;

struct Projects {
    access: ProjectsAccess,
    history: ProjectsHistory,
    hold: Mutex<Option<Hold>>,
    resolve_barrier: Option<Barrier>,
    preparing: Notify,
    commit: Notify,
    resolutions: AtomicUsize,
    writes: AtomicUsize,
    available: AtomicBool,
}

impl Projects {
    fn register() -> (Self, ProductionInputGrant, ProductionRecoveryGrant) {
        let (input, recovery, _, access) = bind_projects_input();
        (
            Self {
                access,
                history: ProjectsHistory {
                    store: Uuid::from_u128(1).into(),
                    generation: Uuid::from_u128(2).into(),
                },
                hold: Mutex::new(None),
                resolve_barrier: None,
                preparing: Notify::new(),
                commit: Notify::new(),
                resolutions: AtomicUsize::new(0),
                writes: AtomicUsize::new(0),
                available: AtomicBool::new(true),
            },
            input,
            recovery,
        )
    }
}

impl InputPreparation for Projects {
    fn resolve<'a>(
        &'a self,
        grant: &'a ProductionInputGrant,
        _caller: &'a Caller,
        selection: InputSelection,
    ) -> Operation<'a, BoundInput> {
        self.resolutions.fetch_add(1, Ordering::Relaxed);
        Box::pin(async move {
            self.access.input(grant)?;
            if let Some(barrier) = &self.resolve_barrier {
                barrier.wait().await;
            }
            Ok(BoundInput {
                history: self.history,
                submitter: Uuid::from_u128(3).into(),
                selection,
                original: Original {
                    id: Uuid::from_u128(4).into(),
                    size: ByteCount(NonZeroU64::new(11).unwrap()),
                    digest: Sha256Digest([5; 32]),
                    format: InputFormat::Gcode,
                },
            })
        })
    }

    fn prepare<'a>(
        &'a self,
        grant: &'a ProductionInputGrant,
        _caller: &'a Caller,
        preparation: Preparation,
    ) -> Operation<'a, Prepared> {
        Box::pin(async move {
            self.access.input(grant)?;
            if self.writes.fetch_add(1, Ordering::Relaxed) != 0 {
                return Err(InputError::Conflict);
            }
            self.preparing.notify_one();
            self.commit.notified().await;
            *self.hold.lock().unwrap() = Some(preparation.request_hold());
            Err(InputError::Unavailable) // commit succeeded but reply was lost
        })
    }
}

impl HoldStatusReader for Projects {
    fn status<'a>(
        &'a self,
        grant: &'a ProductionRecoveryGrant,
        hold: Hold,
    ) -> Operation<'a, Option<HoldStatus>> {
        Box::pin(async move {
            self.access.recovery(grant)?;
            if !self.available.load(Ordering::Relaxed) {
                return Err(InputError::Unavailable);
            }
            hold.input.check_history(self.history)?;
            self.hold
                .lock()
                .unwrap()
                .map(|saved| {
                    saved.check_retry(hold)?;
                    Ok(HoldStatus::Request(RequestState::Pending))
                })
                .transpose()
        })
    }
}

fn selected(id: u128) -> InputSelection {
    InputSelection {
        source: Source::Artifact(Uuid::from_u128(id).into()),
        plate: Plate::Loose,
    }
}

#[tokio::test]
async fn a_racing_duplicate_and_a_lost_reply_do_not_reissue_preparation() {
    let db = support::Database::fresh().await;
    let store = db.open().await.unwrap();
    let (projects, input, recovery) = Projects::register();
    let (issuer, _) = bind_caller_audience();
    let caller = issuer.issue(ProfileId::from(Uuid::from_u128(3)));
    let request = Uuid::from_u128(6).into();
    let prepare =
        |selection| store.prepare_request_input(&projects, &input, &caller, request, selection);
    let recover = || store.recover_request_input(&projects, &recovery, request);
    assert_eq!(recover().await.unwrap(), RequestInputRecovery::Unjournaled);

    let result = {
        let attempt = prepare(selected(7));
        tokio::pin!(attempt);
        tokio::select! {
            premature = &mut attempt => panic!("prepare returned before the owner checkpoint: {premature:?}"),
            () = projects.preparing.notified() => {}
        }
        assert_eq!(recover().await.unwrap(), RequestInputRecovery::Unconfirmed);
        assert!(matches!(
            prepare(selected(7)).await,
            Err(PreparationError::AlreadyJournaled)
        ));
        assert!(matches!(
            prepare(selected(8)).await,
            Err(PreparationError::AlreadyJournaled)
        ));
        projects.commit.notify_one();
        attempt.await
    };
    assert!(matches!(
        result,
        Err(PreparationError::Projects(InputError::Unavailable))
    ));
    drop(store);
    let restarted = db.open().await.unwrap();
    projects.available.store(false, Ordering::Relaxed);
    assert!(matches!(
        restarted
            .recover_request_input(&projects, &recovery, request)
            .await,
        Err(PreparationError::Projects(InputError::Unavailable))
    ));
    projects.available.store(true, Ordering::Relaxed);
    assert_eq!(
        restarted
            .recover_request_input(&projects, &recovery, request)
            .await
            .unwrap(),
        RequestInputRecovery::Committed(RequestState::Pending)
    );
    assert_eq!(projects.resolutions.load(Ordering::Relaxed), 1);
    assert_eq!(projects.writes.load(Ordering::Relaxed), 1);
    assert_eq!(db.queue_counts().await, (0, 0));
}

#[tokio::test]
async fn only_the_winner_of_two_initial_intents_calls_projects_to_acquire() {
    let db = support::Database::fresh().await;
    let store = db.open().await.unwrap();
    let (mut projects, input, _) = Projects::register();
    projects.resolve_barrier = Some(Barrier::new(2));
    projects.commit.notify_one();
    let (issuer, _) = bind_caller_audience();
    let caller = issuer.issue(ProfileId::from(Uuid::from_u128(3)));
    let request = Uuid::from_u128(6).into();
    let prepare =
        |selection| store.prepare_request_input(&projects, &input, &caller, request, selection);

    let results = tokio::join!(prepare(selected(7)), prepare(selected(8)));
    assert!(matches!(
        results,
        (
            Err(PreparationError::AlreadyJournaled),
            Err(PreparationError::Projects(InputError::Unavailable))
        ) | (
            Err(PreparationError::Projects(InputError::Unavailable)),
            Err(PreparationError::AlreadyJournaled)
        )
    ));
    assert_eq!(projects.resolutions.load(Ordering::Relaxed), 2);
    assert_eq!(projects.writes.load(Ordering::Relaxed), 1);
    assert_eq!(db.queue_counts().await, (0, 0));
}
