use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Mutex as StdMutex;
use std::time::SystemTime;

use prism3d_contracts::storage::objects_v1::Operation;
use prism3d_storage::registry::{TierOutcome, TierStep, TieringOwner};
use tokio::sync::{OwnedMutexGuard, oneshot};

use super::*;

#[path = "acceptance.rs"]
mod acceptance;

fn due() -> SystemTime {
    UNIX_EPOCH + AGE
}

pub(crate) async fn run_once(
    objects: &LocalObjects<&LocalRegistry>,
    grant: &OwnerGrant,
    request: TransferRequest,
) -> TierOutcome {
    let journal = Journal::new([Some(request)]);
    let reports = journal.run(objects, grant, due()).await.unwrap();
    let [(reported, outcome)] = reports.as_slice() else {
        panic!("expected a single owner report");
    };
    assert_eq!(*reported, request);
    *outcome
}

enum Eligibility {
    Ready,
    Active,
    WithdrawAfterCopy(PathBuf),
    Denied,
}

// The owner can stop the worker while its last item is still in flight.
// Only acknowledged outcomes should survive in this stand-in journal.
struct Journal {
    pending: StdMutex<VecDeque<Option<TransferRequest>>>,
    stop: StdMutex<Option<oneshot::Sender<()>>>,
    eligibility: Eligibility,
    permit: Arc<Mutex<()>>,
    reports: StdMutex<Vec<(TransferRequest, TierOutcome)>>,
    lose_ack: bool,
}

impl TieringOwner for Journal {
    type Permit = OwnedMutexGuard<()>;

    fn next(&self, _: SystemTime) -> Operation<'_, Option<TransferRequest>> {
        Box::pin(async {
            let mut pending = self.pending.lock().unwrap();
            let next = pending.pop_front().ok_or(StorageError::Missing)?;
            if pending.is_empty() {
                self.stop.lock().unwrap().take().unwrap().send(()).unwrap();
            }
            Ok(next)
        })
    }

    fn authorize(&self, _: TransferRequest) -> Operation<'_, Option<Self::Permit>> {
        Box::pin(async {
            match &self.eligibility {
                Eligibility::Active => return Ok(None),
                Eligibility::Denied => return Err(StorageError::Forbidden),
                Eligibility::WithdrawAfterCopy(root) if !candidates(root).is_empty() => {
                    return Ok(None);
                }
                Eligibility::Ready | Eligibility::WithdrawAfterCopy(_) => (),
            }
            Ok(Some(self.permit.clone().try_lock_owned().unwrap()))
        })
    }

    fn record(&self, request: TransferRequest, outcome: TierOutcome) -> Operation<'_, ()> {
        Box::pin(async move {
            if self.lose_ack {
                return Err(StorageError::Unavailable);
            }
            self.reports.lock().unwrap().push((request, outcome));
            Ok(())
        })
    }
}

impl Journal {
    fn new(pending: impl IntoIterator<Item = Option<TransferRequest>>) -> Self {
        Self {
            pending: StdMutex::new(pending.into_iter().collect()),
            stop: StdMutex::default(),
            eligibility: Eligibility::Ready,
            permit: Arc::default(),
            reports: StdMutex::default(),
            lose_ack: false,
        }
    }

    async fn run(
        &self,
        objects: &LocalObjects<&LocalRegistry>,
        grant: &OwnerGrant,
        now: SystemTime,
    ) -> Result<Vec<(TransferRequest, TierOutcome)>, StorageError> {
        let (stop, stopped) = oneshot::channel();
        *self.stop.lock().unwrap() = Some(stop);
        objects
            .run_tiering(grant, self, Duration::from_millis(1), || now, stopped)
            .await?;
        Ok(self.reports.lock().unwrap().clone())
    }
}

#[tokio::test]
async fn the_worker_requires_a_valid_grant_and_a_nonzero_interval_before_selection() {
    let temp = tempfile::tempdir().unwrap();
    let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();
    let registry = sqlite(&temp, &pool).await;
    let id = Uuid::new_v4().into();
    let (grant, access) = bind_owner(id);
    let (wrong, _) = bind_owner(id);
    let objects = registry.objects(access);
    let owner = Journal::new([]);
    assert_eq!(
        owner.run(&objects, &wrong, due()).await,
        Err(StorageError::Forbidden)
    );
    let (_stop, stopped) = oneshot::channel();
    assert_eq!(
        objects
            .run_tiering(&grant, &owner, Duration::ZERO, due, stopped)
            .await,
        Err(StorageError::Conflict)
    );
    assert_eq!(
        owner.run(&objects, &grant, due()).await,
        Err(StorageError::Missing)
    );
}

#[tokio::test]
async fn stopping_a_sleeping_worker_does_not_drain_the_owners_queue() {
    let temp = tempfile::tempdir().unwrap();
    let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();
    let registry = Arc::new(sqlite(&temp, &pool).await);
    let case = setup(&registry).await;
    let (grant, access) = bind_owner(case.owner);
    let objects = registry.owned_objects(access);
    let (stop, stopped) = oneshot::channel();
    let (idle, selected) = oneshot::channel();
    let owner = Journal::new([None, Some(case.transfer)]);
    let clock = StdMutex::new(Some(idle));
    tokio::time::pause();
    let started = tokio::time::Instant::now();
    let worker = tokio::spawn(async move {
        objects
            .run_tiering(
                &grant,
                &owner,
                AGE,
                || {
                    clock
                        .lock()
                        .unwrap()
                        .take()
                        .unwrap()
                        .send(tokio::time::Instant::now())
                        .unwrap();
                    due()
                },
                stopped,
            )
            .await
    });
    assert!(selected.await.unwrap() >= started + AGE);
    drop(stop);
    assert_eq!(worker.await.unwrap(), Ok(()));
    tokio::time::resume();
    let (grant, access) = bind_owner(case.owner);
    assert_eq!(
        registry
            .objects(access)
            .transfer_status(&grant, case.transfer)
            .await,
        Err(StorageError::Missing)
    );
}

#[tokio::test]
async fn retries_report_the_blocked_step_and_keep_the_same_candidate() {
    on_both_engines(async |fixture| {
        let registry = single_slot(&fixture).await;
        let case = setup(&registry).await;
        let copy = case.transfer;
        let (grant, access) = bind_owner(case.owner);
        let objects = registry.objects(access);
        objects.reserve_transfer(&grant, copy, due()).await.unwrap();
        let archive = fixture.path(OTHER);
        let offline = archive.with_extension("offline");
        fs::rename(archive, &offline).unwrap();
        let mut changed = copy;
        changed.finalized_at += AGE;
        let attempts = Journal::new([Some(changed), Some(copy)]);
        assert_eq!(
            attempts.run(&objects, &grant, due()).await.unwrap(),
            [
                (
                    changed,
                    TierOutcome::Blocked {
                        step: TierStep::Reconcile,
                        reason: StorageError::Conflict
                    }
                ),
                (
                    copy,
                    TierOutcome::Blocked {
                        step: TierStep::Copy,
                        reason: StorageError::Unavailable
                    }
                ),
            ]
        );
        fs::rename(&offline, archive).unwrap();
        objects.copy_transfer(&grant, copy).await.unwrap();
        let files = candidates(archive);
        fs::rename(archive, &offline).unwrap();
        let pending = Journal::new([Some(copy)]);
        assert_eq!(
            pending.run(&objects, &grant, due()).await.unwrap(),
            [(
                copy,
                TierOutcome::Blocked {
                    step: TierStep::Switch,
                    reason: StorageError::Unavailable
                }
            )]
        );
        fs::rename(offline, archive).unwrap();
        let retry = Journal::new([Some(copy)]);
        assert_eq!(
            retry.run(&objects, &grant, due()).await.unwrap(),
            [(copy, TierOutcome::Switched)]
        );
        assert_eq!(candidates(archive), files);
    })
    .await;
}

#[tokio::test]
async fn an_idle_pass_and_an_early_rule_leave_the_original_until_the_exact_deadline() {
    on_both_engines(async |fixture| {
        let registry = fixture.connect().await;
        let case = setup(&registry).await;
        let copy = case.transfer;
        let (grant, access) = bind_owner(case.owner);
        let objects = registry.objects(access);
        let early = Journal::new([None, Some(copy)]);
        assert_eq!(
            early
                .run(&objects, &grant, due() - Duration::from_nanos(1))
                .await
                .unwrap(),
            [(copy, TierOutcome::Stay)]
        );
        assert_eq!(
            objects.transfer_status(&grant, copy).await,
            Err(StorageError::Missing)
        );
        let ready = Journal::new([Some(copy)]);
        assert_eq!(
            ready.run(&objects, &grant, due()).await.unwrap(),
            [(copy, TierOutcome::Switched)]
        );
        fs::rename(
            fixture.path(ROOT),
            fixture.path(ROOT).with_extension("offline"),
        )
        .unwrap();
        let mut reader = objects
            .open_range(&grant, copy.reference, range(0, BYTES.len() as u64))
            .await
            .unwrap();
        assert_eq!(drain(&mut *reader).await, BYTES);
    })
    .await;
}

#[tokio::test]
async fn a_blocked_request_does_not_stop_the_next_eligible_version() {
    on_both_engines(async |fixture| {
        let registry = single_slot(&fixture).await;
        let case = setup(&registry).await;
        let (grant, access) = bind_owner(case.owner);
        let objects = registry.objects(access);
        let copy = case.transfer;
        let bytes = &[0x12; 4097];
        let original = request(case.original.location, bytes);
        let large = TransferRequest {
            id: Uuid::new_v4().into(),
            reference: published(&objects, &grant, original, bytes).await.reference,
            ..copy
        };
        let batch = Journal::new([Some(large), Some(copy)]);
        assert_eq!(
            batch.run(&objects, &grant, due()).await.unwrap(),
            [
                (
                    large,
                    TierOutcome::Blocked {
                        step: TierStep::Reserve,
                        reason: StorageError::Capacity
                    }
                ),
                (copy, TierOutcome::Switched),
            ]
        );
        assert_eq!(
            objects.transfer_status(&grant, large).await,
            Err(StorageError::Missing)
        );
        assert_eq!(
            objects.transfer_status(&grant, copy).await,
            Ok(TransferStatus::Switched)
        );
        assert_eq!(candidates(fixture.path(OTHER)).len(), 1);
    })
    .await;
}

#[tokio::test]
async fn an_active_capture_or_denied_selection_never_reserves_bytes() {
    on_both_engines(async |fixture| {
        let registry = fixture.connect().await;
        let case = setup(&registry).await;
        let copy = case.transfer;
        let (grant, access) = bind_owner(case.owner);
        let objects = registry.objects(access);
        let mut active = Journal::new([Some(copy)]);
        active.eligibility = Eligibility::Active;
        assert_eq!(
            active.run(&objects, &grant, due()).await.unwrap(),
            [(copy, TierOutcome::Stay)]
        );
        let mut denied = Journal::new([Some(copy)]);
        denied.eligibility = Eligibility::Denied;
        assert_eq!(
            denied.run(&objects, &grant, due()).await.unwrap(),
            [(
                copy,
                TierOutcome::Blocked {
                    step: TierStep::Authorize,
                    reason: StorageError::Forbidden
                }
            )]
        );
        assert_eq!(
            objects.transfer_status(&grant, copy).await,
            Err(StorageError::Missing)
        );
        assert!(candidates(fixture.path(OTHER)).is_empty());
    })
    .await;
}

#[tokio::test]
async fn ineligible_retries_keep_the_reservation_and_preserve_the_owners_refusal() {
    on_both_engines(async |fixture| {
        let registry = single_slot(&fixture).await;
        let case = setup(&registry).await;
        let copy = case.transfer;
        let (grant, access) = bind_owner(case.owner);
        let objects = registry.objects(access);
        objects.reserve_transfer(&grant, copy, due()).await.unwrap();

        let mut owner = Journal::new([Some(copy)]);
        owner.eligibility = Eligibility::Active;
        assert_eq!(
            owner.run(&objects, &grant, due()).await.unwrap(),
            [(
                copy,
                TierOutcome::Blocked {
                    step: TierStep::Authorize,
                    reason: StorageError::Conflict
                }
            )]
        );
        assert_eq!(
            objects.transfer_status(&grant, copy).await,
            Ok(TransferStatus::Reserved)
        );
        assert!(candidates(fixture.path(OTHER)).is_empty());
        assert_eq!(
            objects
                .reserve(&grant, request(case.destination, b""))
                .await,
            Err(StorageError::Capacity)
        );

        objects.copy_transfer(&grant, copy).await.unwrap();
        let files = candidates(fixture.path(OTHER));
        let mut denied = Journal::new([Some(copy)]);
        denied.eligibility = Eligibility::Denied;
        assert_eq!(
            denied.run(&objects, &grant, due()).await.unwrap(),
            [(
                copy,
                TierOutcome::Blocked {
                    step: TierStep::Authorize,
                    reason: StorageError::Forbidden
                }
            )]
        );
        assert_eq!(
            objects.transfer_status(&grant, copy).await,
            Ok(TransferStatus::Verified)
        );
        assert_eq!(candidates(fixture.path(OTHER)), files);
        assert_eq!(fs::read(&files[0]).unwrap(), BYTES);
    })
    .await;
}

#[tokio::test]
async fn withdrawn_approval_after_copy_keeps_the_source_live_until_an_authorized_retry() {
    on_both_engines(async |fixture| {
        let registry = single_slot(&fixture).await;
        let case = setup(&registry).await;
        let copy = case.transfer;
        let (grant, access) = bind_owner(case.owner);
        let objects = registry.objects(access);
        let mut owner = Journal::new([Some(copy)]);
        owner.eligibility = Eligibility::WithdrawAfterCopy(fixture.path(OTHER).to_owned());
        assert_eq!(
            owner.run(&objects, &grant, due()).await.unwrap(),
            [(
                copy,
                TierOutcome::Blocked {
                    step: TierStep::Authorize,
                    reason: StorageError::Conflict
                }
            )]
        );
        assert_eq!(
            objects.transfer_status(&grant, copy).await,
            Ok(TransferStatus::Verified)
        );
        let files = candidates(fixture.path(OTHER));
        let mut still_withdrawn = Journal::new([Some(copy)]);
        still_withdrawn.eligibility = Eligibility::Active;
        assert_eq!(
            still_withdrawn.run(&objects, &grant, due()).await.unwrap(),
            [(
                copy,
                TierOutcome::Blocked {
                    step: TierStep::Authorize,
                    reason: StorageError::Conflict
                }
            )]
        );
        let retry = Journal::new([Some(copy)]);
        assert_eq!(
            retry.run(&objects, &grant, due()).await.unwrap(),
            [(copy, TierOutcome::Switched)]
        );
        assert_eq!(candidates(fixture.path(OTHER)), files);
    })
    .await;
}

#[tokio::test]
async fn a_lost_owner_acknowledgement_replays_a_committed_switch_offline() {
    on_both_engines(async |fixture| {
        let registry = fixture.connect().await;
        let case = setup(&registry).await;
        let copy = case.transfer;
        let (grant, access) = bind_owner(case.owner);
        let objects = registry.objects(access);
        let mut owner = Journal::new([Some(copy), Some(copy)]);
        owner.lose_ack = true;
        assert_eq!(
            owner.run(&objects, &grant, due()).await,
            Err(StorageError::Unavailable)
        );
        assert_eq!(
            objects.transfer_status(&grant, copy).await,
            Ok(TransferStatus::Switched)
        );
        objects
            .unassign_policy(&grant, copy.assignment)
            .await
            .unwrap();
        drop(registry);
        let registry = fixture.connect().await;
        let (grant, access) = bind_owner(case.owner);
        let objects = registry.objects(access);
        fs::rename(
            fixture.path(OTHER),
            fixture.path(OTHER).with_extension("offline"),
        )
        .unwrap();
        owner.lose_ack = false;
        owner.eligibility = Eligibility::Denied;
        assert_eq!(
            owner.run(&objects, &grant, due()).await.unwrap(),
            [(copy, TierOutcome::Switched)]
        );
    })
    .await;
}
