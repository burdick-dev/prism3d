use std::time::{Duration, UNIX_EPOCH};

use prism3d::custody::Decision;
use prism3d_contracts::host::identity_v1::{
    Action, Admission, AdmissionTarget, Caller, CallerAudience, Identity, IdentityError, ProfileId,
    bind_caller_audience,
};
use prism3d_contracts::storage::objects_v1::{
    ByteRange, LocationId, ReleaseRequest, StorageError, bind_owner,
};
use prism3d_storage::registry::{
    PlacementPolicy, PolicySubject, ReclaimTarget, TierReclaimTarget, TierRetirement,
    TierTransition, TierTrigger, TransferRequest, TransferStatus,
};

use super::*;
use workshop::Catalog;

// The ordinary Admin can configure a policy and inspect charges. It never
// gets an installation grant or permission to decide that a file is unused.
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

fn admin() -> (Admin, Caller) {
    let (issuer, audience) = bind_caller_audience();
    (
        Admin(audience),
        issuer.issue(ProfileId::from(Uuid::new_v4())),
    )
}

pub(super) async fn charge(w: &Workshop, location: LocationId) -> u64 {
    let (identity, caller) = admin();
    w.installation
        .storage()
        .admin(&identity)
        .capacity(&caller, location)
        .await
        .unwrap()
        .charged_bytes
}

async fn prepare_transfer(w: &Workshop) -> (TransferRequest, LocationId) {
    let storage = w.installation.storage();
    let pin = w.archive.pin;
    let destination = storage.register("archive", "Cold").await.unwrap().id;
    let (identity, caller) = admin();
    let age = Duration::from_secs(60);
    let policy = PlacementPolicy {
        initial: pin.location,
        transition: Some(TierTransition {
            destination,
            trigger: TierTrigger::Age(age),
        }),
    };
    let saved = storage
        .admin(&identity)
        .save_policy(&caller, None, "Archive", policy)
        .await
        .unwrap();
    let (grant, access) = bind_owner(pin.version.owner);
    let objects = storage.objects(access);
    let assignment = objects
        .assign_policy(&grant, PolicySubject(Uuid::new_v4()), None, saved.version)
        .await
        .unwrap();
    let request = TransferRequest {
        id: Uuid::new_v4().into(),
        assignment,
        reference: pin.version.reference,
        finalized_at: UNIX_EPOCH,
    };
    assert_eq!(
        objects
            .reserve_transfer(&grant, request, UNIX_EPOCH + age)
            .await,
        Ok(Some(TransferStatus::Reserved))
    );
    (request, destination)
}

pub(super) async fn target(w: &Workshop) -> ReclaimTarget {
    let pin = w.archive.pin;
    ReclaimTarget {
        lineage: w
            .installation
            .storage()
            .installation()
            .await
            .unwrap()
            .lineage,
        owner: pin.version.owner,
        location: pin.location,
        write: Uuid::from_u128(41).into(),
        release: ReleaseRequest {
            id: Uuid::from_u128(42).into(),
            reference: pin.version.reference,
        },
    }
}

#[tokio::test]
async fn a_transfer_in_progress_keeps_its_source_even_with_a_matching_release() {
    let w = Workshop::new().await;
    let _client = w.connect();
    let (_, destination) = prepare_transfer(&w).await;
    let storage = w.installation.storage();
    let original = target(&w).await;
    let (grant, access) = bind_owner(original.owner);
    let objects = storage.objects(access);
    w.supervisor.record.write().await.decision = Some((
        original.release.reference.object,
        point().history,
        Decision::Released(original),
    ));
    let remove = || objects.reclaim_local(&grant, original.release);
    assert_eq!(remove().await, Err(StorageError::Uncertain));
    w.archive.unlink(storage).await;
    assert_eq!(remove().await, Err(StorageError::Uncertain));
    assert_eq!(charge(&w, original.location).await, 4096);
    assert_eq!(charge(&w, destination).await, 4096);
}

#[tokio::test]
async fn source_and_final_backing_require_separate_decisions_and_refund_each_charge_once() {
    use TierRetirement::{Backing, Source};
    let w = Workshop::new().await;
    let _client = w.connect();
    let (request, destination) = prepare_transfer(&w).await;
    let storage = w.installation.storage();
    let original = target(&w).await;
    let (grant, access) = bind_owner(original.owner);
    let objects = storage.objects(access);
    let retire = |part| objects.reclaim_tier_local(&grant, request, part);
    objects.copy_transfer(&grant, request).await.unwrap();
    let path = w.files.path().join("archive");
    let backing = path
        .read_dir()
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .find_map(|name| {
            name.to_str()?
                .strip_prefix(".prism3d-stage-")?
                .parse::<Uuid>()
                .ok()
        })
        .unwrap()
        .into();
    let target = TierReclaimTarget {
        lineage: original.lineage,
        owner: original.owner,
        request,
        source_write: original.write,
        source: original.location,
        destination,
        backing,
        part: Source,
    };
    let select = async |physical, decision| {
        w.supervisor.record.write().await.decision = Some((physical, point().history, decision));
    };
    assert_eq!(retire(Source).await, Err(StorageError::Conflict));
    let reader = objects
        .open_range(
            &grant,
            request.reference,
            ByteRange {
                offset: 0,
                length: 1,
            },
        )
        .await
        .unwrap();
    objects.switch_transfer(&grant, request).await.unwrap();
    // An admitted ordinary reader can outlive the release ports. Rebinding
    // must not lose the file lock or make the switch a removal decision.
    drop(_client);
    let _restarted = w.connect();
    assert_eq!(charge(&w, original.location).await, 4096);
    assert_eq!(charge(&w, destination).await, 4096);
    assert_eq!(retire(Source).await, Err(StorageError::Uncertain));
    select(request.reference.object, Decision::Released(original)).await;
    assert_eq!(retire(Source).await, Err(StorageError::Uncertain));
    select(request.reference.object, Decision::Retired(target)).await;
    assert_eq!(retire(Source).await, Err(StorageError::Unavailable));
    drop(reader);
    retire(Source).await.unwrap();
    retire(Source).await.unwrap();
    assert_eq!(charge(&w, original.location).await, 0);
    let part = Backing(original.release.id);
    assert_eq!(retire(part).await, Err(StorageError::Conflict));
    w.archive.unlink(storage).await;
    assert_eq!(retire(part).await, Err(StorageError::Uncertain));
    select(
        backing,
        Decision::Retired(TierReclaimTarget { part, ..target }),
    )
    .await;
    retire(part).await.unwrap();
    retire(part).await.unwrap();
    assert_eq!(charge(&w, destination).await, 0);
}

impl Catalog {
    async fn interrupt_credit(&self) {
        match self {
            Self::Sqlite(pool) => sqlx::query(
                "create trigger stop_credit before update of charged_bytes on storage_locations
                 begin select raise(ignore); end",
            )
            .execute(pool)
            .await
            .unwrap()
            .rows_affected(),
            Self::Postgres(pool) => sqlx::raw_sql(
                "create function skip_credit() returns trigger language plpgsql as $$
                 begin return null; end; $$;
                 create trigger stop_credit before update of charged_bytes on storage_locations
                 for each row execute function skip_credit();",
            )
            .execute(pool)
            .await
            .unwrap()
            .rows_affected(),
        };
    }

    async fn resume_credit(&self) {
        match self {
            Self::Sqlite(pool) => sqlx::query("drop trigger stop_credit")
                .execute(pool)
                .await
                .unwrap()
                .rows_affected(),
            Self::Postgres(pool) => sqlx::query("drop trigger stop_credit on storage_locations")
                .execute(pool)
                .await
                .unwrap()
                .rows_affected(),
        };
    }
}

#[tokio::test]
async fn interrupted_credit_needs_fresh_custody_even_when_the_file_is_already_gone() {
    let w = Workshop::new().await;
    let client = w.connect();
    let target = target(&w).await;
    let registry = w.installation.storage();
    w.archive.unlink(registry).await;
    let (grant, access) = bind_owner(target.owner);
    let objects = registry.objects(access);
    let remove = || objects.reclaim_local(&grant, target.release);
    w.catalog.interrupt_credit().await;
    let decision = Decision::Released(target);
    w.supervisor.record.write().await.decision =
        Some((target.release.reference.object, point().history, decision));
    assert_eq!(remove().await, Err(StorageError::Uncertain));
    assert_eq!(charge(&w, target.location).await, 4096);
    drop(client);
    w.catalog.resume_credit().await;
    let _restarted = w.connect();
    let mut old = point().history;
    old.timeline = Uuid::new_v4().into();
    w.supervisor.record.write().await.decision =
        Some((target.release.reference.object, old, decision));
    assert_eq!(remove().await, Err(StorageError::Uncertain));
    assert_eq!(charge(&w, target.location).await, 4096);
    w.supervisor.record.write().await.decision =
        Some((target.release.reference.object, point().history, decision));
    remove().await.unwrap();
    remove().await.unwrap();
    assert_eq!(charge(&w, target.location).await, 0);
}
