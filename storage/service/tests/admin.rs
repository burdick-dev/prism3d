#![cfg(all(feature = "registry", any(target_os = "linux", target_os = "macos")))]

#[path = "admin/capacity.rs"]
mod capacity;
mod common;
#[path = "admin/limits.rs"]
mod limits;
#[path = "admin/policies.rs"]
mod policies;
#[path = "admin/settings.rs"]
mod settings;

use std::future::{Future, ready};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use common::{OTHER, ROOT, on_both_engines};
use prism3d_contracts::host::identity_v1::{
    Action, Admission, AdmissionTarget, Caller, CallerAudience, CallerIssuer, Identity,
    IdentityError, bind_caller_audience,
};
use prism3d_contracts::storage::objects_v1::{Content, WriteRequest, WriteStatus, bind_owner};
use prism3d_storage::registry::{AdminError, RegistryError};
use tokio::fs;
use uuid::Uuid;

#[tokio::test]
async fn admin_enrollment_uses_a_deployment_root_key_not_a_path() {
    on_both_engines(async |fixture| {
        let (issuer, host) = bind_host();
        let caller = host.sign_in(&issuer);
        let registry = fixture.connect().await;
        let admin = registry.admin(&host);

        let other = fixture.path(OTHER);
        let path = other.to_str().unwrap();
        assert_eq!(
            admin.register_local(&caller, path, "Local").await,
            Err(AdminError::Unavailable)
        );
        assert!(
            fs::read_dir(other)
                .await
                .unwrap()
                .next_entry()
                .await
                .unwrap()
                .is_none()
        );
        assert_eq!(
            admin.register_local(&caller, ROOT, " ").await,
            Err(AdminError::InvalidName)
        );

        let location = admin
            .register_local(&caller, ROOT, "  Local  ")
            .await
            .unwrap();
        assert_eq!(location.name, "Local");
        assert_eq!(registry.location(location.id).await.unwrap(), location);
        assert_eq!(
            admin.register_local(&caller, ROOT, "Already bound").await,
            Err(AdminError::Conflict)
        );
    })
    .await;
}

#[tokio::test]
async fn removal_preserves_bootstrap_and_requires_the_current_revision() {
    on_both_engines(async |fixture| {
        let (issuer, host) = bind_host();
        let caller = host.sign_in(&issuer);
        let registry = fixture.connect().await;
        let admin = registry.admin(&host);
        let installation = registry.installation().await.unwrap();
        let bootstrap = registry
            .initialize_fresh_local(installation.initial, ROOT, "Bootstrap")
            .await
            .unwrap();
        assert_eq!(
            admin.remove_empty(&caller, bootstrap).await,
            Err(AdminError::Conflict)
        );
        // Failed removal must not clear the persisted enrollment intent.
        assert!(
            registry
                .initialize_fresh_local(installation.initial, ROOT, "Bootstrap")
                .await
                .is_ok()
        );

        let disposable = registry.register(OTHER, "Archive").await.unwrap();
        let id = disposable.id;
        let marker = fixture.path(OTHER).join(".prism3d-storage");
        let before = fs::read(&marker).await.unwrap();
        let current = registry
            .rename(id, disposable.revision, "Archive renamed")
            .await
            .unwrap();
        assert_eq!(
            admin.remove_empty(&caller, disposable).await,
            Err(AdminError::Conflict)
        );
        admin.remove_empty(&caller, current).await.unwrap();
        assert!(matches!(
            registry.location(id).await,
            Err(RegistryError::Missing)
        ));
        assert_eq!(fs::read(marker).await.unwrap(), before);
        assert_eq!(
            admin.register_local(&caller, OTHER, "Replacement").await,
            Err(AdminError::Conflict)
        );
    })
    .await;
}

#[tokio::test]
async fn an_authorized_removal_does_not_forget_a_location_with_an_unpublished_reservation() {
    on_both_engines(async |fixture| {
        let (issuer, host) = bind_host();
        let caller = host.sign_in(&issuer);
        let registry = fixture.connect().await;
        let location = registry.register(ROOT, "Library").await.unwrap();
        let id = location.id;
        let (owner, access) = bind_owner(Uuid::new_v4().into());
        let request = WriteRequest {
            id: Uuid::new_v4().into(),
            location: id,
            content: Content {
                bytes: 1,
                sha256: [1; 32],
            },
        };
        assert_eq!(
            registry.objects(access).reserve(&owner, request).await,
            Ok(WriteStatus::Reserved)
        );
        assert_eq!(
            registry.admin(&host).remove_empty(&caller, location).await,
            Err(AdminError::Conflict)
        );
        assert_eq!(registry.location(id).await.unwrap().id, id);
    })
    .await;
}

#[tokio::test]
async fn admin_rename_rejects_a_stale_revision_without_changing_the_winning_edit() {
    on_both_engines(async |fixture| {
        let (issuer, host) = bind_host();
        let caller = host.sign_in(&issuer);
        let registry = fixture.connect().await;
        let original = registry.register(ROOT, "Original").await.unwrap();

        let admin = registry.admin(&host);
        let renamed = admin
            .rename_location(&caller, original.id, original.revision, "Renamed")
            .await
            .unwrap();
        assert_eq!(renamed.id, original.id);
        assert_eq!(renamed.name, "Renamed");
        assert_ne!(renamed.revision, original.revision);
        assert_eq!(
            admin
                .rename_location(&caller, original.id, original.revision, "Stale")
                .await,
            Err(AdminError::Conflict)
        );
        assert_eq!(registry.location(original.id).await.unwrap(), renamed);
    })
    .await;
}

#[tokio::test]
async fn admin_probe_returns_only_root_verification_not_a_handle_or_private_content() {
    on_both_engines(async |fixture| {
        let (issuer, host) = bind_host();
        let caller = host.sign_in(&issuer);
        let registry = fixture.connect().await;
        let location = registry.register(ROOT, "Local").await.unwrap();
        let path = fixture.path(ROOT);
        fs::write(path.join("private-object"), b"private content")
            .await
            .unwrap();
        let admin = registry.admin(&host);

        let () = admin.probe_local(&caller, location.id).await.unwrap();
        assert_eq!(
            admin.probe_local(&caller, Uuid::nil().into()).await,
            Err(AdminError::Missing)
        );

        let detached = path.with_file_name("detached");
        fs::rename(path, &detached).await.unwrap();
        assert_eq!(
            admin.probe_local(&caller, location.id).await,
            Err(AdminError::Unavailable)
        );
        fs::create_dir(path).await.unwrap();
        assert_eq!(
            admin.probe_local(&caller, location.id).await,
            Err(AdminError::WrongRoot)
        );
        // The probe did not initialize the replacement.
        fs::remove_dir(path).await.unwrap();
        fs::rename(detached, path).await.unwrap();
        let () = admin.probe_local(&caller, location.id).await.unwrap();
    })
    .await;
}

#[tokio::test]
async fn guests_members_and_foreign_callers_are_refused_before_validation_or_lookup() {
    on_both_engines(async |fixture| {
        let (issuer, host) = bind_host();
        let (foreign, _) = bind_caller_audience();
        let registry = fixture.connect().await;
        let location = registry.register(ROOT, "Local").await.unwrap();
        let admin = registry.admin(&host);
        for caller in [
            issuer.issue(Evidence::Guest),
            issuer.issue(Evidence::Member),
            host.sign_in(&foreign),
        ] {
            let unknown = Uuid::nil().into();
            assert_eq!(
                admin.register_local(&caller, "not configured", " ").await,
                Err(AdminError::Forbidden)
            );
            assert_eq!(
                admin
                    .rename_location(&caller, unknown, location.revision, " ")
                    .await,
                Err(AdminError::Forbidden)
            );
            assert_eq!(
                admin.probe_local(&caller, unknown).await,
                Err(AdminError::Forbidden)
            );
            assert_eq!(
                admin.probe_local(&caller, location.id).await,
                Err(AdminError::Forbidden)
            );
            assert_eq!(
                admin.capacity(&caller, unknown).await,
                Err(AdminError::Forbidden)
            );
            assert_eq!(
                admin.capacity(&caller, location.id).await,
                Err(AdminError::Forbidden)
            );
        }
    })
    .await;
}

#[tokio::test]
async fn revocation_blocks_the_next_operation_on_an_already_used_admin_handle() {
    on_both_engines(async |fixture| {
        let (issuer, host) = bind_host();
        let caller = host.sign_in(&issuer);
        let registry = fixture.connect().await;
        let admin = registry.admin(&host);
        let original = admin.register_local(&caller, ROOT, "Local").await.unwrap();
        let () = admin.probe_local(&caller, original.id).await.unwrap();

        host.generation.fetch_add(1, Ordering::Relaxed);
        assert_eq!(
            admin.register_local(&caller, OTHER, "Second").await,
            Err(AdminError::Forbidden)
        );
        assert_eq!(
            admin
                .rename_location(&caller, original.id, original.revision, "Revoked edit")
                .await,
            Err(AdminError::Forbidden)
        );
        assert_eq!(
            admin.probe_local(&caller, original.id).await,
            Err(AdminError::Forbidden)
        );
        assert_eq!(registry.location(original.id).await.unwrap(), original);
        let fresh = host.sign_in(&issuer);
        let second = admin.register_local(&fresh, OTHER, "Second").await.unwrap();
        assert_eq!(second.name, "Second");
    })
    .await;
}

#[tokio::test]
async fn an_identity_outage_fails_closed_and_does_not_prevent_a_retry_after_recovery() {
    on_both_engines(async |fixture| {
        let (issuer, host) = bind_host();
        let caller = host.sign_in(&issuer);
        let registry = fixture.connect().await;
        let admin = registry.admin(&host);

        host.available.store(false, Ordering::Relaxed);
        assert_eq!(
            admin.probe_local(&caller, Uuid::nil().into()).await,
            Err(AdminError::Unavailable)
        );
        assert_eq!(
            admin.register_local(&caller, ROOT, "Local").await,
            Err(AdminError::Unavailable)
        );
        host.available.store(true, Ordering::Relaxed);
        let location = admin.register_local(&caller, ROOT, "Local").await.unwrap();
        assert_eq!(registry.location(location.id).await.unwrap(), location);
    })
    .await;
}

enum Evidence {
    Guest,
    Member,
    Admin { generation: u64 },
}

struct Host {
    audience: CallerAudience,
    generation: AtomicU64,
    available: AtomicBool,
}

fn bind_host() -> (CallerIssuer, Host) {
    let (issuer, audience) = bind_caller_audience();
    let host = Host {
        audience,
        generation: AtomicU64::new(1),
        available: AtomicBool::new(true),
    };
    (issuer, host)
}

type Decision<'a> = Pin<Box<dyn Future<Output = Result<Admission, IdentityError>> + Send + 'a>>;

impl Host {
    fn sign_in(&self, issuer: &CallerIssuer) -> Caller {
        issuer.issue(Evidence::Admin {
            generation: self.generation.load(Ordering::Relaxed),
        })
    }

    fn administer(&self, caller: &Caller) -> Result<Admission, IdentityError> {
        let evidence = self.audience.evidence::<Evidence>(caller)?;
        if !self.available.load(Ordering::Relaxed) {
            return Err(IdentityError::Unavailable);
        }
        match evidence {
            // Even if a Host adapter supplies only guest admission, it is
            // not evidence of an authorized profile.
            Evidence::Guest => Ok(Admission::Guest),
            Evidence::Member => Err(IdentityError::Forbidden),
            Evidence::Admin { generation }
                if *generation == self.generation.load(Ordering::Relaxed) =>
            {
                Ok(Admission::Profile(Uuid::from_u128(1).into()))
            }
            Evidence::Admin { .. } => Err(IdentityError::NotAdmitted),
        }
    }
}

impl Identity for Host {
    fn admit<'a>(&'a self, _: &'a Caller, _: AdmissionTarget) -> Decision<'a> {
        panic!("admission alone cannot authorize Storage administration");
    }

    fn authorize<'a>(&'a self, caller: &'a Caller, action: Action) -> Decision<'a> {
        assert_eq!(action, Action::Administer);
        Box::pin(ready(self.administer(caller)))
    }
}
