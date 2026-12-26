use std::time::{SystemTime, UNIX_EPOCH};

use prism3d_contracts::host::identity_v1::{
    Action, Admission, AdmissionTarget, Caller, CallerAudience, Identity, IdentityError, ProfileId,
    bind_caller_audience,
};
use prism3d_contracts::storage::objects_v1::StorageError;
use prism3d_storage::registry::{
    PlacementPolicy, PolicyAssignment, PolicyVersion, TierPreview, TierTransition, TierTrigger,
};
use project_service::{ProjectTierOutcome as Outcome, ProjectTierStep as Step, ProjectTiering};

use super::*;
use crate::revisions::uuid;

#[path = "tiering_recovery.rs"]
mod recovery;
#[path = "tiering_snapshots.rs"]
mod snapshots;

struct Admin(CallerAudience);

impl Identity for Admin {
    fn admit<'a>(
        &'a self,
        _: &'a Caller,
        _: AdmissionTarget,
    ) -> std::pin::Pin<Box<dyn Future<Output = Result<Admission, IdentityError>> + Send + 'a>> {
        Box::pin(async { Err(IdentityError::Forbidden) })
    }

    fn authorize<'a>(
        &'a self,
        caller: &'a Caller,
        action: Action,
    ) -> std::pin::Pin<Box<dyn Future<Output = Result<Admission, IdentityError>> + Send + 'a>> {
        Box::pin(async move {
            assert_eq!(action, Action::Administer);
            Ok(Admission::Profile(*self.0.evidence(caller)?))
        })
    }
}

async fn policy(
    registry: &LocalRegistry,
    source: Uuid,
    transition: Option<TierTransition>,
    previous: Option<PolicyVersion>,
) -> PolicyVersion {
    let (issuer, audience) = bind_caller_audience();
    let caller = issuer.issue(ProfileId::from(Uuid::new_v4()));
    registry
        .admin(&Admin(audience))
        .save_policy(
            &caller,
            previous,
            "Archive project",
            PlacementPolicy {
                initial: source.into(),
                transition,
            },
        )
        .await
        .unwrap()
        .version
}

pub(crate) async fn save_policy(
    registry: &LocalRegistry,
    source: Uuid,
    destination: Uuid,
    trigger: TierTrigger,
) -> PolicyVersion {
    policy(
        registry,
        source,
        Some(TierTransition {
            destination: destination.into(),
            trigger,
        }),
        None,
    )
    .await
}

const PRESSURE: TierTrigger = TierTrigger::AvailableBytesAtMost(1 << 60);

impl ManagedMove {
    fn project(&self) -> Uuid {
        project_id(&self.case.project)
    }
    fn revision(&self) -> Uuid {
        uuid(&self.case.project["location_revision"])
    }
    fn tiers(&self) -> ProjectTiering {
        self.case.api.staging.tiering().unwrap()
    }

    async fn approve(&self, trigger: TierTrigger) -> PolicyAssignment {
        let version = save_policy(
            &self.registry,
            self.source.into(),
            uuid(&self.case.archive),
            trigger,
        )
        .await;
        self.tiers()
            .approve(
                self.case.writer,
                self.project(),
                self.revision(),
                None,
                version,
            )
            .await
            .unwrap()
    }

    async fn restart(&mut self) {
        let managed = project_service::ManagedStorage::from_registry(
            self.registry.installation().await.unwrap().lineage,
            self.registry.clone(),
            self.source,
        );
        self.case.api = Api::start_on(
            self.case.api.database.clone(),
            Config::default().with_managed_storage(managed),
        )
        .await;
    }

    async fn charges(&self) -> (i64, i64) {
        sqlx::query_as("select charged_bytes, pending_bytes from storage_locations where id = $1")
            .bind(uuid(&self.case.archive))
            .fetch_one(&self.storage_db.pool)
            .await
            .unwrap()
    }
}

#[tokio::test]
async fn default_changes_and_policies_without_transitions_do_not_move_a_project() {
    let m = ManagedMove::start().await;
    let case = &m.case;
    let tiers = m.tiers();
    let id = m.project();
    let initial = settings::read(&case.api, case.writer).await;
    settings::save(
        &case.api,
        Some(case.writer),
        json!({
            "action":"make_default", "id":case.archive, "revision":initial["revision"]
        }),
        200,
    )
    .await;
    assert_eq!(
        tiers.preview(case.writer, id, UNIX_EPOCH).await,
        Ok(TierPreview::Stay)
    );
    assert_eq!(tiers.run_once(id, UNIX_EPOCH).await, Ok(Outcome::Stay));
    let saved = policy(&m.registry, m.source.into(), None, None).await;
    let admin = Uuid::new_v4();
    settings::read(&case.api, admin).await;
    assert_eq!(
        tiers.approve(admin, id, m.revision(), None, saved).await,
        Err(StorageError::Missing)
    );
    assert_eq!(
        tiers
            .approve(case.writer, id, Uuid::new_v4(), None, saved)
            .await,
        Err(StorageError::Conflict)
    );
    let assigned = tiers
        .approve(case.writer, id, m.revision(), None, saved)
        .await
        .unwrap();
    assert_eq!(tiers.assignment(case.writer, id).await, Ok(Some(assigned)));
    assert_eq!(
        tiers.preview(admin, id, UNIX_EPOCH).await,
        Err(StorageError::Missing)
    );
    assert_eq!(tiers.status(admin, id).await, Err(StorageError::Missing));
    assert_eq!(
        tiers.withdraw(admin, assigned).await,
        Err(StorageError::Missing)
    );
    assert_eq!(tiers.run_once(id, UNIX_EPOCH).await, Ok(Outcome::Stay));
    assert_eq!(
        case.detail(case.writer).await["location_id"],
        case.project["location_id"]
    );
    assert_eq!(m.charges().await, (0, 0));
}

async fn add_pinned_file(m: &ManagedMove) -> (Uuid, SystemTime) {
    let step = response_json(
        m.case.save_step(Uuid::new_v4(), None, b"geometry").await,
        201,
    )
    .await;
    let revision = uuid(&step["revision_id"]);
    let at = chrono::DateTime::from_timestamp(4_102_444_800, 0).unwrap();
    owner_sql!(
        m.case.api.pool(),
        sqlx::query("update project_file_revisions set saved_at=$1, pinned=true where id=$2")
            .bind(at)
            .bind(revision),
        execute
    )
    .unwrap();
    (revision, at.into())
}

#[tokio::test]
async fn age_starts_at_the_newest_retained_revision_and_the_whole_selection_moves_once() {
    use project_service::retention::{Reference, State, Target};
    let mut m = ManagedMove::with_archive_quota(Some(6 * 4096)).await;
    let id = m.project();
    let writer = m.case.writer;
    let other = local::upload(Uuid::new_v4(), m.source.into(), FILE_NAME, &fixture());
    let shared = response_json(local::send(&m.case.api, writer, other).await, 201).await;
    let (revision, at) = add_pinned_file(&m).await;
    let hold = Reference {
        id: Uuid::new_v4(),
        profile: writer,
        target: Target::Revision {
            project: id,
            revision: uuid(&m.case.project["revision_id"]),
        },
    };
    assert_eq!(
        hold.acquire(m.case.api.pool()).await.unwrap(),
        State::Pending
    );
    let snapshot = snapshot_export::snapshot(&m.case.api, id, writer).await;
    let age = Duration::from_hours(24);
    let approved = m.approve(TierTrigger::Age(age)).await;
    let due = at + age;
    assert_eq!(
        m.tiers().run_once(id, due - Duration::from_secs(1)).await,
        Ok(Outcome::Stay)
    );
    assert_eq!(
        m.tiers().preview(writer, id, due).await,
        Ok(TierPreview::WouldMove {
            destination: uuid(&m.case.archive).into(),
            versions: 6,
            charge_bytes: 6 * 4096,
        })
    );
    assert_eq!(m.charges().await, (0, 0));
    let started = originals::download(&m.case.api, writer, &m.case.project).await;
    assert_eq!(m.tiers().run_once(id, due).await, Ok(Outcome::Switched));
    assert_eq!(started.bytes().await.unwrap().as_ref(), fixture());
    let moved = m.case.detail(writer).await;
    assert_eq!(moved["location_id"], m.case.archive);
    assert_ne!(
        moved["location_revision"],
        m.case.project["location_revision"]
    );
    let charges = (6 * 4096, 0);
    assert_eq!(m.charges().await, charges);
    m.restart().await;
    let receipt = m.tiers().status(writer, id).await.unwrap().unwrap();
    assert_eq!(receipt.assignment, approved);
    assert!(receipt.switched);
    assert_eq!(m.tiers().run_once(id, due).await, Ok(Outcome::Switched));
    assert_eq!(m.case.detail(writer).await, moved);
    assert_eq!(m.charges().await, charges);
    let pin: bool = owner_sql!(
        m.case.api.pool(),
        sqlx::query_scalar("select pinned from project_file_revisions where id=$1").bind(revision),
        fetch_one
    )
    .unwrap();
    assert!(pin);
    assert_eq!(
        hold.acquire(m.case.api.pool()).await.unwrap(),
        State::Pending
    );
    let path = format!("/{id}/snapshots/{snapshot}/download");
    let (manifest, _) = snapshot_export::unpack(m.case.api.get(&path, Some(writer)).await).await;
    assert_eq!(manifest["project_id"], json!(id));
    originals::assert_bytes(&m.case.api, writer, &moved, &fixture()).await;
    originals::assert_bytes(&m.case.api, writer, &shared, &fixture()).await;
}

async fn run_one_tick(m: &ManagedMove) {
    let (stop, stopping) = tokio::sync::oneshot::channel();
    let worker = m.tiers().run(stopping);
    tokio::pin!(worker);
    tokio::time::pause();
    assert!(futures_util::poll!(&mut worker).is_pending());
    // Let the paused runtime dispatch the worker deadline, including
    // Tokio's millisecond timer rounding, before requesting shutdown.
    tokio::time::sleep(Duration::from_secs(11)).await;
    assert!(futures_util::poll!(&mut worker).is_pending());
    tokio::time::resume();
    drop(stop);
    worker.await;
}

#[tokio::test]
async fn the_supervised_worker_finishes_an_admitted_pressure_move_at_shutdown() {
    let m = ManagedMove::start().await;
    m.approve(PRESSURE).await;
    run_one_tick(&m).await;
    assert_eq!(
        m.case.detail(m.case.writer).await["location_id"],
        m.case.archive
    );
}

#[tokio::test]
async fn a_manual_move_is_not_an_automatic_receipt_even_at_the_same_destination() {
    let m = ManagedMove::start().await;
    let case = &m.case;
    let approved = m.approve(PRESSURE).await;
    let moved = case
        .move_to(case.writer, &case.project, &case.archive, 200)
        .await;
    run_one_tick(&m).await;
    let status = m
        .tiers()
        .status(case.writer, m.project())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(status.blocked_step, Some(Step::Selection));
    assert_eq!(status.assignment, approved);
    assert!(!status.switched);
    assert_eq!(case.detail(case.writer).await, moved);
    assert_eq!(m.charges().await, (5 * 4096, 0));
}

#[tokio::test]
async fn a_missing_journal_is_not_an_idle_queue() {
    let m = ManagedMove::start().await;
    let tiers = m.tiers();
    m.approve(PRESSURE).await;
    owner_sql!(
        m.case.api.pool(),
        sqlx::query("alter table project_tier_moves rename to unavailable"),
        execute
    )
    .unwrap();
    assert_eq!(
        tiers.run_once(m.project(), UNIX_EPOCH).await,
        Err(StorageError::Uncertain)
    );
    run_one_tick(&m).await;
    assert_eq!(m.charges().await, (0, 0));
    owner_sql!(
        m.case.api.pool(),
        sqlx::query("alter table unavailable rename to project_tier_moves"),
        execute
    )
    .unwrap();
    assert_eq!(
        tiers.run_once(m.project(), UNIX_EPOCH).await,
        Ok(Outcome::Switched)
    );
}

#[tokio::test]
async fn insufficient_capacity_or_lost_approval_stops_before_any_copy() {
    let m = ManagedMove::with_archive_quota(Some(4096)).await;
    let tiers = m.tiers();
    let writer = m.case.writer;
    let id = m.project();
    let assigned = m.approve(PRESSURE).await;
    assert_eq!(
        tiers.run_once(id, UNIX_EPOCH).await,
        Ok(Outcome::Blocked {
            step: Step::Preview,
            reason: StorageError::Capacity,
        })
    );
    let status = tiers.status(writer, id).await.unwrap().unwrap();
    assert_eq!(status.blocked_step, Some(Step::Preview));
    assert_eq!(status.destination, None);
    policy(&m.registry, m.source.into(), None, Some(assigned.policy)).await;
    assert_eq!(
        tiers.run_once(id, UNIX_EPOCH).await,
        Ok(Outcome::Blocked {
            step: Step::Preview,
            reason: StorageError::Conflict,
        })
    );
    tiers.withdraw(writer, assigned).await.unwrap();
    assert_eq!(tiers.assignment(writer, id).await, Ok(None));
    assert_eq!(tiers.status(writer, id).await, Ok(None));
    assert_eq!(tiers.run_once(id, UNIX_EPOCH).await, Ok(Outcome::Stay));
    assert_eq!(m.charges().await, (0, 0));
    assert_eq!(
        m.case.detail(writer).await["location_id"],
        m.case.project["location_id"]
    );
}
