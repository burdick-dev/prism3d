use std::time::{Duration, UNIX_EPOCH};

use prism3d_contracts::storage::objects_v1::{LocationId, StorageError};
use prism3d_storage::registry::{
    LocalRegistry, PlacementPolicy, PolicyAssignment, PolicySubject, SavedPolicy, TierPreview,
    TierTransition, TierTrigger, TierUnit,
};
use sqlx::{Connection, SqliteConnection, sqlite::SqliteConnectOptions};

use super::*;

async fn tiers(registry: &LocalRegistry) -> (LocationId, LocationId) {
    let source = registry.register(ROOT, "Source").await.unwrap().id;
    let archive = registry.register(OTHER, "Archive").await.unwrap().id;
    (source, archive)
}

fn rule(initial: LocationId, destination: LocationId, trigger: TierTrigger) -> PlacementPolicy {
    PlacementPolicy {
        initial,
        transition: Some(TierTransition {
            destination,
            trigger,
        }),
    }
}

#[tokio::test]
async fn invalid_tiers_and_unrepresentable_thresholds_leave_no_policy() {
    on_both_engines(async |fixture| {
        let registry = fixture.connect().await;
        let (source, archive) = tiers(&registry).await;
        let (issuer, host) = bind_host();
        let caller = host.sign_in(&issuer);
        let admin = registry.admin(&host);
        let age = TierTrigger::Age(Duration::from_nanos(123_456_789));
        let policy = rule(source, archive, age);
        assert_eq!(
            admin.save_policy(&caller, None, "  ", policy).await,
            Err(AdminError::InvalidName)
        );
        let missing = Uuid::new_v4().into();
        for invalid in [rule(source, missing, age), rule(missing, archive, age)] {
            assert_eq!(
                admin.save_policy(&caller, None, "Test", invalid).await,
                Err(AdminError::Missing)
            );
        }
        for invalid in [
            rule(source, source, age),
            rule(source, archive, TierTrigger::Age(Duration::MAX)),
            rule(source, archive, TierTrigger::AvailableBytesAtMost(u64::MAX)),
        ] {
            assert_eq!(
                admin.save_policy(&caller, None, "Test", invalid).await,
                Err(AdminError::Conflict)
            );
        }
        assert!(admin.policies(&caller).await.unwrap().is_empty());
    })
    .await;
}

#[tokio::test]
async fn an_admin_policy_preserves_both_tiers_and_its_exact_age_across_restart() {
    on_both_engines(async |fixture| {
        let registry = fixture.connect().await;
        let (source, archive) = tiers(&registry).await;
        let (issuer, host) = bind_host();
        let caller = host.sign_in(&issuer);
        let denied = issuer.issue(Evidence::Member);
        let admin = registry.admin(&host);
        let age = TierTrigger::Age(Duration::from_nanos(123_456_789));
        let policy = rule(source, archive, age);
        assert_eq!(admin.policies(&denied).await, Err(AdminError::Forbidden));
        assert_eq!(
            admin.save_policy(&denied, None, "", policy).await,
            Err(AdminError::Forbidden)
        );
        let saved = admin
            .save_policy(&caller, None, "  First  ", policy)
            .await
            .unwrap();
        assert_eq!(saved.name, "First");
        assert_eq!(saved.placement, policy);
        assert_eq!(
            admin.save_policy(&caller, None, "FIRST", policy).await,
            Err(AdminError::Conflict)
        );
        assert_eq!(
            admin.remove_policy(&denied, saved.version).await,
            Err(AdminError::Forbidden)
        );
        for id in [source, archive] {
            let location = registry.location(id).await.unwrap();
            assert_eq!(
                admin.remove_empty(&caller, location).await,
                Err(AdminError::Conflict)
            );
        }
        let restarted = fixture.connect().await;
        let admin = restarted.admin(&host);
        assert_eq!(admin.policies(&caller).await.unwrap(), [saved]);
    })
    .await;
}

#[tokio::test]
async fn an_unconfirmed_bucket_cannot_become_a_policy_destination() {
    let pool = sqlx::SqlitePool::connect("sqlite::memory:").await.unwrap();
    let directory = tempfile::tempdir().unwrap();
    let roots = [(ROOT.to_owned(), directory.path().canonicalize().unwrap())].into();
    let registry = LocalRegistry::sqlite(pool.clone(), roots).await.unwrap();
    let source = registry.register(ROOT, "Source").await.unwrap().id;
    let pending = Uuid::new_v4();
    // Simulate an enrollment interrupted after claiming the bucket, before
    // confirmation of the remote marker. A foreign key alone would allow it.
    sqlx::query(
        "insert into storage_locations
         (id, name, name_key, revision, root_key, marker, bucket_binding, bucket_credentials)
         values ($1, 'Bucket', 'bucket', $2, 'remote', $3, zeroblob(32), zeroblob(1))",
    )
    .bind(pending)
    .bind(Uuid::new_v4())
    .bind(Uuid::new_v4())
    .execute(&pool)
    .await
    .unwrap();
    let (issuer, host) = bind_host();
    let caller = host.sign_in(&issuer);
    let admin = registry.admin(&host);
    let placement = rule(source, pending.into(), TierTrigger::Age(Duration::ZERO));
    assert_eq!(
        admin.save_policy(&caller, None, "Cold", placement).await,
        Err(AdminError::Conflict)
    );
    assert!(admin.policies(&caller).await.unwrap().is_empty());
}

#[tokio::test]
async fn a_changed_rule_needs_fresh_owner_approval_even_after_restart() {
    on_both_engines(async |fixture| {
        let registry = fixture.connect().await;
        let (source, archive) = tiers(&registry).await;
        let (issuer, host) = bind_host();
        let caller = host.sign_in(&issuer);
        let admin = registry.admin(&host);
        let stay = PlacementPolicy {
            initial: source,
            transition: None,
        };
        let first = admin
            .save_policy(&caller, None, "Local", stay)
            .await
            .unwrap();
        let owner = Uuid::new_v4().into();
        let (grant, access) = bind_owner(owner);
        let objects = registry.objects(access);
        let subject = PolicySubject(Uuid::new_v4());
        let saved = objects
            .assign_policy(&grant, subject, None, first.version)
            .await
            .unwrap();
        assert_eq!(objects.resolve_policy(&grant, saved).await, Ok(stay));
        let pressure = rule(source, archive, TierTrigger::AvailableBytesAtMost(1234));
        let edited = admin
            .save_policy(&caller, Some(first.version), "Tiered", pressure)
            .await
            .unwrap();
        assert_ne!(edited.version, first.version);
        assert!(edited.version.same_policy(first.version));
        assert_eq!(
            admin.remove_policy(&caller, edited.version).await,
            Err(AdminError::Conflict)
        );
        drop(registry);

        let registry = fixture.connect().await;
        let (grant, access) = bind_owner(owner);
        let objects = registry.objects(access);
        assert_eq!(
            objects.policy_assignment(&grant, subject).await,
            Ok(Some(saved))
        );
        assert_eq!(
            objects.resolve_policy(&grant, saved).await,
            Err(StorageError::Conflict)
        );
        assert_eq!(
            objects
                .assign_policy(&grant, subject, Some(saved), first.version)
                .await,
            Err(StorageError::Conflict)
        );
        let approved = objects
            .assign_policy(&grant, subject, Some(saved), edited.version)
            .await
            .unwrap();
        assert_eq!(objects.resolve_policy(&grant, approved).await, Ok(pressure));
        assert_eq!(
            objects.unassign_policy(&grant, saved).await,
            Err(StorageError::Conflict)
        );
        objects.unassign_policy(&grant, approved).await.unwrap();
        assert_eq!(objects.policy_assignment(&grant, subject).await, Ok(None));
        let admin = registry.admin(&host);
        admin.remove_policy(&caller, edited.version).await.unwrap();
        assert!(admin.policies(&caller).await.unwrap().is_empty());
        admin
            .remove_empty(&caller, registry.location(archive).await.unwrap())
            .await
            .unwrap();
    })
    .await;
}

#[tokio::test]
async fn an_accepted_rule_previews_only_the_current_assignment_and_reserves_nothing() {
    on_both_engines(async |fixture| {
        let registry = fixture.connect().await;
        let (source, archive) = tiers(&registry).await;
        let (issuer, host) = bind_host();
        let caller = host.sign_in(&issuer);
        let admin = registry.admin(&host);
        let policy = rule(source, archive, TierTrigger::Age(Duration::from_nanos(1)));
        let saved = admin
            .save_policy(&caller, None, "Cold", policy)
            .await
            .unwrap();
        let (grant, access) = bind_owner(Uuid::new_v4().into());
        let objects = registry.objects(access);
        let (foreign, _) = bind_owner(Uuid::new_v4().into());
        assert_eq!(
            objects.policy_choices(&foreign, source).await,
            Err(StorageError::Forbidden)
        );
        assert_eq!(objects.policy_choices(&grant, archive).await, Ok(vec![]));
        let choices = objects.policy_choices(&grant, source).await.unwrap();
        assert_eq!(choices.as_slice(), std::slice::from_ref(&saved));
        let key = PolicySubject(Uuid::new_v4());
        let assigned = objects
            .assign_policy(&grant, key, None, saved.version)
            .await
            .unwrap();
        let initial = objects
            .resolve_policy(&grant, assigned)
            .await
            .unwrap()
            .initial;
        assert_eq!(initial, source);
        let intent = capacity::empty(initial);
        objects.reserve(&grant, intent).await.unwrap();
        objects
            .stage(&grant, intent.id, &mut capacity::Empty)
            .await
            .unwrap();
        objects.verify(&grant, intent.id).await.unwrap();
        let reference = objects.publish(&grant, intent.id).await.unwrap();
        let unit = TierUnit::Finalized {
            reference,
            finalized_at: UNIX_EPOCH,
        };
        let preview = |now| objects.preview_assignment(&grant, assigned, unit, now);
        assert_eq!(preview(UNIX_EPOCH).await, Ok(TierPreview::Stay));
        let due = UNIX_EPOCH + Duration::from_nanos(1);
        assert_eq!(
            preview(due).await,
            Ok(TierPreview::WouldMove {
                destination: archive,
                versions: 1,
                charge_bytes: 4096
            })
        );
        objects.unassign_policy(&grant, assigned).await.unwrap();
        assert_eq!(preview(due).await, Err(StorageError::Conflict));
        let remaining = admin.capacity(&caller, archive).await.unwrap();
        assert_eq!((remaining.charged_bytes, remaining.pending_bytes), (0, 0));
    })
    .await;
}

#[tokio::test]
async fn two_catalog_editors_cannot_replace_or_delete_the_winning_revision() {
    on_both_engines(async |fixture| {
        let registry = fixture.connect().await;
        let (source, archive) = tiers(&registry).await;
        let (issuer, host) = bind_host();
        let caller = host.sign_in(&issuer);
        let admin = registry.admin(&host);
        let placement = rule(source, archive, TierTrigger::Age(Duration::ZERO));
        let first = admin
            .save_policy(&caller, None, "Initial", placement)
            .await
            .unwrap();
        let other = fixture.connect().await;
        let peer = other.admin(&host);
        let expected = Some(first.version);
        let winner = match tokio::join!(
            admin.save_policy(&caller, expected, "Left", placement),
            peer.save_policy(&caller, expected, "Right", placement)
        ) {
            (Ok(saved), Err(AdminError::Conflict)) | (Err(AdminError::Conflict), Ok(saved)) => {
                saved
            }
            results => panic!("only one revision can win: {results:?}"),
        };
        assert_eq!(
            admin.remove_policy(&caller, first.version).await,
            Err(AdminError::Conflict)
        );
        assert_eq!(admin.policies(&caller).await.unwrap(), [winner]);
        let (grant, access) = bind_owner(Uuid::new_v4().into());
        let objects = registry.objects(access);
        let subject = PolicySubject(Uuid::new_v4());
        assert_eq!(
            objects
                .assign_policy(&grant, subject, None, first.version)
                .await,
            Err(StorageError::Conflict)
        );
        assert_eq!(objects.policy_assignment(&grant, subject).await, Ok(None));
    })
    .await;
}

async fn assert_writers_excluded(database: &common::Database, assignment: PolicyAssignment) {
    match database {
        common::Database::Sqlite(path) => {
            // A deferred read would let a second connection reserve the writer.
            let options = SqliteConnectOptions::new()
                .filename(path)
                .busy_timeout(Duration::ZERO);
            let mut writer = SqliteConnection::connect_with(&options).await.unwrap();
            let error = writer
                .begin_with("BEGIN IMMEDIATE")
                .await
                .expect_err("the hold must reserve the SQLite writer");
            assert_eq!(
                error.as_database_error().unwrap().code().as_deref(),
                Some("5")
            );
        }
        common::Database::Postgres(postgres) => {
            // Probe both rows independently, including edits to non-key columns.
            for (sql, revision) in [
                (
                    "select 1 from storage_policies where revision = $1 for no key update nowait",
                    assignment.policy.revision,
                ),
                (
                    "select 1 from storage_policy_assignments
                     where revision = $1 for no key update nowait",
                    assignment.revision,
                ),
            ] {
                let error = sqlx::query(sql)
                    .bind(revision)
                    .execute(&postgres.pool)
                    .await
                    .expect_err(sql);
                assert_eq!(
                    error.as_database_error().unwrap().code().as_deref(),
                    Some("55P03")
                );
            }
        }
    }
}

#[tokio::test]
async fn a_held_assignment_excludes_edits_and_withdrawal_until_cancellation() {
    on_both_engines(async |fixture| {
        let registry = fixture.connect().await;
        let (source, archive) = tiers(&registry).await;
        let (issuer, host) = bind_host();
        let caller = host.sign_in(&issuer);
        let admin = registry.admin(&host);
        let placement = rule(source, archive, TierTrigger::Age(Duration::ZERO));
        let saved = admin
            .save_policy(&caller, None, "Cold", placement)
            .await
            .unwrap();
        let (grant, access) = bind_owner(Uuid::new_v4().into());
        let objects = registry.objects(access);
        let subject = PolicySubject(Uuid::new_v4());
        let assigned = objects
            .assign_policy(&grant, subject, None, saved.version)
            .await
            .unwrap();
        let hold = objects.hold_assignment(&grant, assigned).await.unwrap();
        let commit = tokio::spawn(async move {
            let _hold = hold;
            std::future::pending::<()>().await;
        });
        assert_writers_excluded(&fixture.database, assigned).await;
        commit.abort();
        assert!(commit.await.unwrap_err().is_cancelled());

        let edited = admin
            .save_policy(&caller, Some(saved.version), "Renamed", placement)
            .await
            .unwrap();
        // Neither the stale policy nor substituting its unapproved revision
        // can authorize a retry after the edit.
        let unapproved = PolicyAssignment {
            policy: edited.version,
            ..assigned
        };
        for stale in [assigned, unapproved] {
            assert_eq!(
                objects.hold_assignment(&grant, stale).await.map(drop),
                Err(StorageError::Conflict)
            );
        }
        objects.unassign_policy(&grant, assigned).await.unwrap();
        assert_eq!(objects.policy_assignment(&grant, subject).await, Ok(None));
    })
    .await;
}

#[tokio::test]
async fn a_withdrawn_selection_cannot_be_replayed_against_an_identical_new_one() {
    on_both_engines(async |fixture| {
        let registry = fixture.connect().await;
        let (source, archive) = tiers(&registry).await;
        let (issuer, host) = bind_host();
        let caller = host.sign_in(&issuer);
        let admin = registry.admin(&host);
        let placement = rule(source, archive, TierTrigger::Age(Duration::ZERO));
        let first = admin
            .save_policy(&caller, None, "First", placement)
            .await
            .unwrap();
        let second = admin
            .save_policy(&caller, None, "Second", placement)
            .await
            .unwrap();
        assert!(!first.version.same_policy(second.version));
        let (grant, access) = bind_owner(Uuid::new_v4().into());
        let objects = registry.objects(access);
        let subject = PolicySubject(Uuid::new_v4());
        let save = || objects.assign_policy(&grant, subject, None, first.version);
        let old = save().await.unwrap();
        assert_eq!(save().await, Err(StorageError::Conflict));
        objects.unassign_policy(&grant, old).await.unwrap();
        assert_eq!(
            objects.hold_assignment(&grant, old).await.map(drop),
            Err(StorageError::Conflict)
        );
        let current = save().await.unwrap();
        assert_ne!(old, current);
        assert_eq!(
            objects.hold_assignment(&grant, old).await.map(drop),
            Err(StorageError::Conflict)
        );
        assert_eq!(
            objects.resolve_policy(&grant, old).await,
            Err(StorageError::Conflict)
        );
        assert_eq!(
            objects.unassign_policy(&grant, old).await,
            Err(StorageError::Conflict)
        );
        assert_eq!(
            objects
                .assign_policy(&grant, subject, Some(old), second.version)
                .await,
            Err(StorageError::Conflict)
        );
        assert_eq!(
            objects.policy_assignment(&grant, subject).await,
            Ok(Some(current))
        );
    })
    .await;
}

#[tokio::test]
async fn the_same_subject_id_is_independent_for_each_owner() {
    on_both_engines(async |fixture| {
        let registry = fixture.connect().await;
        let (source, archive) = tiers(&registry).await;
        let (issuer, host) = bind_host();
        let policy = rule(source, archive, TierTrigger::Age(Duration::from_secs(1)));
        let SavedPolicy { version, .. } = registry
            .admin(&host)
            .save_policy(&host.sign_in(&issuer), None, "Cold", policy)
            .await
            .unwrap();
        let (left, access) = bind_owner(Uuid::new_v4().into());
        let a = registry.objects(access);
        let (right, access) = bind_owner(Uuid::new_v4().into());
        let b = registry.objects(access);
        let key = PolicySubject(Uuid::new_v4());
        let another = PolicySubject(Uuid::new_v4());
        let first = a.assign_policy(&left, key, None, version).await.unwrap();
        assert_eq!(
            a.policy_assignment(&right, key).await,
            Err(StorageError::Forbidden)
        );
        assert_eq!(
            a.assign_policy(&right, key, None, version).await,
            Err(StorageError::Forbidden)
        );
        assert_eq!(
            a.resolve_policy(&right, first).await,
            Err(StorageError::Forbidden)
        );
        assert_eq!(
            a.hold_assignment(&right, first).await.map(drop),
            Err(StorageError::Forbidden)
        );
        assert_eq!(
            a.unassign_policy(&right, first).await,
            Err(StorageError::Forbidden)
        );
        assert_eq!(b.policy_assignment(&right, key).await, Ok(None));
        assert_eq!(
            b.resolve_policy(&right, first).await,
            Err(StorageError::Conflict)
        );
        assert_eq!(
            b.hold_assignment(&right, first).await.map(drop),
            Err(StorageError::Conflict)
        );
        assert_eq!(
            a.assign_policy(&left, another, Some(first), version).await,
            Err(StorageError::Conflict)
        );
        let second = b.assign_policy(&right, key, None, version).await.unwrap();
        assert_eq!(
            b.unassign_policy(&right, first).await,
            Err(StorageError::Conflict)
        );
        a.unassign_policy(&left, first).await.unwrap();
        assert_eq!(b.resolve_policy(&right, second).await, Ok(policy));
    })
    .await;
}
