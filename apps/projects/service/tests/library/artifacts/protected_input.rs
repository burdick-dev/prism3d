use std::num::{NonZeroU32, NonZeroU64};
use std::sync::atomic::{AtomicBool, Ordering};

use prism3d_contracts::host::identity_v1::{
    Action, Admission, AdmissionTarget, Caller, CallerAudience, CallerIssuer, Identity,
    IdentityError, ProfileId, bind_caller_audience,
};
use prism3d_contracts::projects::protected_input_v1::{
    BoundInput, ByteCount, ExecutionState, Hold, HoldId, HoldStatus, InputError, InputFormat,
    InputSelection, Plate, Preparation, Prepared, ProductionInputGrant, ProductionRecoveryGrant,
    ProjectsAccess, ProjectsHistory, RequestState, Sha256Digest, Source, bind_projects_input,
};
#[cfg(any(target_os = "linux", target_os = "macos"))]
use prism3d_storage::registry::LocalRegistry;
use production_service::{PreparationError, RequestInputRecovery, Store};
use project_service::LooseInput;

use super::*;

struct Host {
    audience: CallerAudience,
    available: AtomicBool,
    can_submit: AtomicBool,
}

type Decision<'a> =
    std::pin::Pin<Box<dyn Future<Output = Result<Admission, IdentityError>> + Send + 'a>>;

impl Identity for Host {
    fn admit<'a>(&'a self, caller: &'a Caller, target: AdmissionTarget) -> Decision<'a> {
        assert_eq!(target, AdmissionTarget::Profile);
        let profile = self.audience.evidence::<ProfileId>(caller).copied();
        Box::pin(std::future::ready(profile.map(Admission::Profile)))
    }

    fn authorize<'a>(&'a self, caller: &'a Caller, action: Action) -> Decision<'a> {
        assert_eq!(action, Action::Submit);
        if !self.available.load(Ordering::Relaxed) {
            return Box::pin(std::future::ready(Err(IdentityError::Unavailable)));
        }
        if !self.can_submit.load(Ordering::Relaxed) {
            return Box::pin(std::future::ready(Err(IdentityError::Forbidden)));
        }
        self.admit(caller, AdmissionTarget::Profile)
    }
}

struct Fixture {
    storage: Rustfs,
    api: Api,
    host: Arc<Host>,
    issuer: CallerIssuer,
    port: LooseInput,
    grant: ProductionInputGrant,
    recovery: ProductionRecoveryGrant,
    profile: ProfileId,
    history: ProjectsHistory,
    location: Uuid,
}

impl Fixture {
    async fn start() -> Self {
        let storage = Rustfs::start().await;
        let api = Api::start(storage.config()).await;
        let (issuer, audience) = bind_caller_audience();
        let host = Arc::new(Host {
            audience,
            available: AtomicBool::new(true),
            can_submit: AtomicBool::new(true),
        });
        let profile: ProfileId = Uuid::new_v4().into();
        let location = local::location(&api, profile.into()).await;
        let history = ProjectsHistory {
            store: Uuid::new_v4().into(),
            generation: Uuid::new_v4().into(),
        };
        let (grant, recovery, _, access) = bind_projects_input();
        let port = api.staging.loose_input(access, host.clone(), history);
        Self {
            storage,
            api,
            host,
            issuer,
            port,
            grant,
            recovery,
            profile,
            history,
            location,
        }
    }

    async fn upload(&self, owner: ProfileId, name: &str, bytes: &[u8]) -> InputSelection {
        let form = selection(Uuid::new_v4(), self.location, name, bytes);
        let artifact = response_json(send(&self.api, owner.into(), form).await, 201).await;
        InputSelection {
            source: Source::Artifact(uuid(&artifact["id"]).into()),
            plate: Plate::Loose,
        }
    }

    async fn resolve(&self, selection: InputSelection) -> Result<BoundInput, InputError> {
        self.port
            .resolve(&self.grant, &self.issuer.issue(self.profile), selection)
            .await
    }

    async fn prepare(&self, preparation: Preparation) -> Result<Prepared, InputError> {
        self.port
            .prepare(&self.grant, &self.issuer.issue(self.profile), preparation)
            .await
    }

    async fn status(&self, hold: Hold) -> Result<Option<HoldStatus>, InputError> {
        self.port.status(&self.recovery, hold).await
    }

    async fn input(&self) -> InputSelection {
        self.upload(self.profile, NAME, TOOLPATH).await
    }

    async fn holds(&self) -> i64 {
        owner_sql!(
            self.api.pool(),
            sqlx::query_scalar("select count(*) from project_production_references"),
            fetch_one
        )
        .unwrap()
    }

    async fn prep(&self) -> Preparation {
        Preparation {
            input: self.resolve(self.input().await).await.unwrap(),
            request: Uuid::new_v4().into(),
            execution: Some(Uuid::new_v4().into()),
        }
    }

    fn bind(&self, api: &Api, access: ProjectsAccess) -> LooseInput {
        api.staging
            .loose_input(access, self.host.clone(), self.history)
    }
}

const PENDING: Prepared = Prepared {
    request: RequestState::Pending,
    execution: Some(ExecutionState::Pending),
};

#[cfg(any(target_os = "linux", target_os = "macos"))]
async fn managed_api() -> (tempfile::TempDir, test_support::Postgres, Api, Uuid) {
    let (root, storage_db, api, [original, _]) = managed_destinations().await;
    (root, storage_db, api, original)
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
async fn managed_destinations() -> (tempfile::TempDir, test_support::Postgres, Api, [Uuid; 2]) {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().canonicalize().unwrap();
    let library = path.join("library");
    let archive = path.join("archive");
    tokio::fs::create_dir(&library).await.unwrap();
    tokio::fs::create_dir(&archive).await.unwrap();
    let storage_db = test_support::postgres().await;
    let registry = Arc::new(
        LocalRegistry::postgres(
            storage_db.pool.clone(),
            [("library".into(), library), ("archive".into(), archive)].into(),
        )
        .await
        .unwrap(),
    );
    let location = registry
        .register("library", "Local Library")
        .await
        .unwrap()
        .id;
    let second = registry
        .register("archive", "Archive Library")
        .await
        .unwrap()
        .id;
    let storage =
        project_service::ManagedStorage::from_registry(Uuid::new_v4(), registry, location);
    let api = Api::start(Config::default().with_managed_storage(storage)).await;
    // Settings GET reconciles the approved destinations into the Projects projection.
    super::super::settings::read(&api, Uuid::new_v4()).await;
    (root, storage_db, api, [location.into(), second.into()])
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[tokio::test]
async fn retaining_identical_bytes_elsewhere_does_not_prevent_a_location_release() {
    let (_root, storage_db, api, [source, archive]) = managed_destinations().await;
    let owner = Uuid::new_v4();
    let source_upload = selection(Uuid::new_v4(), source, NAME, TOOLPATH);
    let archive_upload = selection(Uuid::new_v4(), archive, NAME, TOOLPATH);
    let expired = response_json(send(&api, owner, source_upload).await, 201).await;
    let retained = response_json(send(&api, owner, archive_upload).await, 201).await;
    super::lifecycle::age(&api, uuid(&expired["id"]), 720).await;
    api.cleanup.pass().await;

    check_original(&api, owner, &retained, TOOLPATH).await;
    let states = sqlx::query_as::<_, (Uuid, bool)>(
        "select location_id, release_id is not null from storage_writes",
    )
    .fetch_all(&storage_db.pool)
    .await
    .unwrap();
    assert_eq!(
        states
            .into_iter()
            .collect::<std::collections::BTreeMap<_, _>>(),
        [(source, true), (archive, false)].into()
    );
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[tokio::test]
async fn managed_retention_releases_only_after_the_last_private_reference_expires() {
    let (_root, storage_db, api, location) = managed_api().await;
    let owner = Uuid::new_v4();
    let another = Uuid::new_v4();
    let upload = || selection(Uuid::new_v4(), location, NAME, TOOLPATH);
    let first = response_json(send(&api, owner, upload()).await, 201).await;
    let second = response_json(send(&api, another, upload()).await, 201).await;
    let first_id = uuid(&first["id"]);
    let second_id = uuid(&second["id"]);
    super::lifecycle::age(&api, first_id, 720).await;
    api.cleanup.pass().await;
    assert_eq!(get(&api, owner, first_id, "/original").await.status(), 404);
    check_original(&api, another, &second, TOOLPATH).await;

    super::lifecycle::age(&api, second_id, 720).await;
    api.cleanup.pass().await;
    assert_eq!(
        get(&api, another, second_id, "/original").await.status(),
        404
    );
    let objects: Vec<(i64, bool)> =
        sqlx::query_as("select bytes, release_id is not null from storage_writes")
            .fetch_all(&storage_db.pool)
            .await
            .unwrap();
    assert_eq!(objects, vec![(TOOLPATH.len() as i64, true)]);
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[tokio::test]
async fn an_uncertain_print_keeps_the_managed_original_past_normal_expiry() {
    use project_service::retention::{Change, Reference, State, Target};

    let (_root, _storage_db, api, location) = managed_api().await;
    let profile = Uuid::new_v4();
    let form = selection(Uuid::new_v4(), location, NAME, TOOLPATH);
    let saved = response_json(send(&api, profile, form).await, 201).await;
    let artifact = uuid(&saved["id"]);
    let hold = Reference {
        id: Uuid::new_v4(),
        profile,
        target: Target::Artifact(artifact),
    };
    hold.acquire(api.pool()).await.unwrap();
    assert_eq!(
        hold.apply(api.pool(), Change::Start).await.unwrap(),
        State::Live
    );
    assert_eq!(
        hold.apply(api.pool(), Change::Uncertain).await.unwrap(),
        State::Uncertain
    );

    super::lifecycle::age(&api, artifact, 720).await;
    api.cleanup.pass().await;
    check_original(&api, profile, &saved, TOOLPATH).await;
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[tokio::test]
async fn storage_administration_does_not_grant_private_artifact_download() {
    let (_root, _storage_db, api, location) = managed_api().await;
    let form = selection(Uuid::new_v4(), location, NAME, TOOLPATH);
    let saved = response_json(send(&api, Uuid::new_v4(), form).await, 201).await;
    let artifact = uuid(&saved["id"]);
    let admin_read =
        axum::http::Request::get(format!("/api/projects/artifacts/{artifact}/original"))
            .header("X-Prism3D-Profile", Uuid::new_v4().to_string())
            .header("X-Prism3D-Role", "admin")
            .body(axum::body::Body::empty())
            .unwrap();
    assert_eq!(
        api.router
            .clone()
            .oneshot(admin_read)
            .await
            .unwrap()
            .status(),
        404
    );
}

#[tokio::test]
async fn production_recovers_the_exact_committed_request_hold_after_session_revocation() {
    let f = Fixture::start().await;
    let db = match f.api.pool().engine() {
        project_service::Engine::Postgres => {
            ProductionDatabase::Postgres(test_support::postgres().await)
        }
        project_service::Engine::Sqlite => ProductionDatabase::Sqlite(tempfile::tempdir().unwrap()),
    };
    let production = db.open().await;
    let selection = f.input().await;
    let caller = f.issuer.issue(f.profile);
    let request = Uuid::new_v4().into();
    assert_eq!(
        production
            .prepare_request_input(&f.port, &f.grant, &caller, request, selection)
            .await
            .unwrap(),
        RequestState::Pending
    );
    f.host.can_submit.store(false, Ordering::Relaxed);
    assert!(matches!(
        production
            .prepare_request_input(&f.port, &f.grant, &caller, Uuid::new_v4().into(), selection)
            .await,
        Err(PreparationError::Projects(InputError::Forbidden))
    ));
    drop(production);

    let restarted = Api::start_on(f.api.database.clone(), f.storage.config()).await;
    let (_, recovery, _, access) = bind_projects_input();
    let port = f.bind(&restarted, access);
    let production = db.open().await;
    assert_eq!(
        production
            .recover_request_input(&port, &recovery, request)
            .await
            .unwrap(),
        RequestInputRecovery::Committed(RequestState::Pending)
    );
    let (_, recovery, _, access) = bind_projects_input();
    let other_history = ProjectsHistory {
        generation: Uuid::new_v4().into(),
        ..f.history
    };
    let port = restarted
        .staging
        .loose_input(access, f.host.clone(), other_history);
    assert!(matches!(
        production
            .recover_request_input(&port, &recovery, request)
            .await,
        Err(PreparationError::Projects(InputError::HistoryChanged))
    ));
    assert_eq!(f.holds().await, 1);
    assert_eq!(db.visible_requests().await, 0);
}

enum ProductionDatabase {
    Postgres(test_support::Postgres),
    Sqlite(tempfile::TempDir),
}

impl ProductionDatabase {
    async fn open(&self) -> Store {
        match self {
            Self::Postgres(db) => Store::connect(&db.url).await.unwrap(),
            Self::Sqlite(dir) => Store::connect_sqlite(&dir.path().join("production.sqlite3"))
                .await
                .unwrap(),
        }
    }

    async fn visible_requests(&self) -> i64 {
        let sql = "select count(*) from plate_requests";
        match self {
            Self::Postgres(db) => sqlx::query_scalar(sql).fetch_one(&db.pool).await.unwrap(),
            Self::Sqlite(dir) => {
                let pool = sqlx::SqlitePool::connect_with(
                    sqlx::sqlite::SqliteConnectOptions::new()
                        .filename(dir.path().join("production.sqlite3")),
                )
                .await
                .unwrap();
                sqlx::query_scalar(sql).fetch_one(&pool).await.unwrap()
            }
        }
    }
}

#[tokio::test]
async fn recovery_reads_exact_existing_obligations_without_the_original_session() {
    let f = Fixture::start().await;
    let p = f.prep().await;
    let request = p.request_hold();
    let execution = p.execution_hold().unwrap();
    assert_eq!(f.status(request).await, Ok(None));
    assert_eq!(f.status(execution.into()).await, Ok(None));
    assert_eq!(f.prepare(p).await, Ok(PENDING));
    owner_sql!(
        f.api.pool(),
        sqlx::query("update project_production_references set state='uncertain' where input_id=$1")
            .bind(Uuid::from(execution.execution)),
        execute
    )
    .unwrap();
    f.host.available.store(false, Ordering::Relaxed);

    let restarted = Api::start_on(f.api.database.clone(), f.storage.config()).await;
    let (_, grant, _, access) = bind_projects_input();
    let port = f.bind(&restarted, access);
    assert_eq!(
        port.status(&grant, request).await,
        Ok(Some(HoldStatus::Request(RequestState::Pending)))
    );
    assert_eq!(
        port.status(&grant, execution.into()).await,
        Ok(Some(HoldStatus::Execution(ExecutionState::Uncertain)))
    );
    assert_eq!(
        port.status(&f.recovery, execution.into()).await,
        Err(InputError::Forbidden)
    );
    assert_eq!(f.holds().await, 2);
}

#[tokio::test]
async fn recovery_distinguishes_legacy_missing_conflicting_and_unavailable_records() {
    let f = Fixture::start().await;
    let p = f.prep().await;
    let request = p.request_hold();
    let execution = p.execution_hold().unwrap();
    owner_sql!(
        f.api.pool(),
        sqlx::query(
            "insert into project_production_references (id,profile_id,artifact_id)
         values ($1,$2,$3)",
        )
        .bind(Uuid::from(p.request))
        .bind(Uuid::from(f.profile))
        .bind(Uuid::from(p.input.original.id)),
        execute
    )
    .unwrap();
    assert_eq!(f.status(request).await, Ok(None));
    assert_eq!(f.prepare(p).await, Ok(PENDING));
    let same_bytes = f.resolve(f.input().await).await.unwrap();
    assert_eq!(same_bytes.original.digest, p.input.original.digest);
    assert_eq!(
        f.status(Hold {
            input: same_bytes,
            ..request
        })
        .await,
        Err(InputError::Conflict)
    );
    let reparented = HoldId::Execution {
        request: Uuid::new_v4().into(),
        execution: execution.execution,
    };
    assert_eq!(
        f.status(Hold {
            id: reparented,
            input: execution.input
        })
        .await,
        Err(InputError::Conflict)
    );

    let history = ProjectsHistory {
        generation: Uuid::new_v4().into(),
        ..f.history
    };
    let (_, grant, _, access) = bind_projects_input();
    let port = f.api.staging.loose_input(access, f.host.clone(), history);
    assert_eq!(
        port.status(&grant, request).await,
        Err(InputError::HistoryChanged)
    );
    let restated = Hold {
        input: BoundInput {
            history,
            ..request.input
        },
        ..request
    };
    assert_eq!(
        port.status(&grant, restated).await,
        Err(InputError::HistoryChanged)
    );
    assert_eq!(f.holds().await, 3);
    owner_sql!(
        f.api.pool(),
        sqlx::query("alter table project_production_references rename to temporarily_unavailable"),
        execute
    )
    .unwrap();
    assert_eq!(f.status(request).await, Err(InputError::Unavailable));
}

#[tokio::test]
async fn protects_the_exact_original_and_retries_across_projects_restart() {
    let f = Fixture::start().await;
    let p = f.prep().await;
    assert_eq!(p.input.history, f.history);
    assert_eq!(p.input.submitter, f.profile);
    assert_eq!(
        p.input.original.digest,
        Sha256Digest(Sha256::digest(TOOLPATH).into())
    );
    assert_eq!(p.input.original.size.0.get(), TOOLPATH.len() as u64);
    assert_eq!(p.input.original.format, InputFormat::Gcode);
    assert_eq!(f.holds().await, 0);
    let (first, retry) = tokio::join!(f.prepare(p), f.prepare(p));
    assert_eq!(first, Ok(PENDING));
    assert_eq!(retry, Ok(PENDING));
    let restarted = Api::start_on(f.api.database.clone(), f.storage.config()).await;
    let (grant, _, _, access) = bind_projects_input();
    let port = f.bind(&restarted, access);
    let caller = f.issuer.issue(f.profile);
    assert_eq!(port.prepare(&grant, &caller, p).await, Ok(PENDING));
    assert_eq!(f.holds().await, 2);
}

#[tokio::test]
async fn authorization_precedes_input_lookup_and_is_rechecked_before_acquiring() {
    let f = Fixture::start().await;
    let p = f.prep().await;
    let caller = f.issuer.issue(f.profile);
    let selection = p.input.selection;
    let (foreign_grant, _, _, _) = bind_projects_input();
    let (foreign_issuer, _) = bind_caller_audience();
    for (grant, caller) in [
        (&foreign_grant, &caller),
        (&f.grant, &foreign_issuer.issue(f.profile)),
        (&f.grant, &f.issuer.issue(ProfileId::from(Uuid::new_v4()))),
    ] {
        assert_eq!(
            f.port.resolve(grant, caller, selection).await,
            Err(InputError::Forbidden)
        );
        assert_eq!(
            f.port.prepare(grant, caller, p).await,
            Err(InputError::Forbidden)
        );
    }
    let absent = InputSelection {
        source: Source::Artifact(Uuid::new_v4().into()),
        ..selection
    };
    assert_eq!(f.resolve(absent).await, Err(InputError::Forbidden));
    f.host.can_submit.store(false, Ordering::Relaxed);
    assert_eq!(f.prepare(p).await, Err(InputError::Forbidden));
    f.host.available.store(false, Ordering::Relaxed);
    assert_eq!(f.prepare(p).await, Err(InputError::Unavailable));
    assert_eq!(f.holds().await, 0);
}

#[tokio::test]
async fn refuses_to_retarget_same_digest_reparent_or_change_the_binding() {
    let f = Fixture::start().await;
    let p = f.prep().await;
    assert_eq!(f.prepare(p).await, Ok(PENDING));
    let other = f.resolve(f.input().await).await.unwrap();
    assert_eq!(p.input.original.digest, other.original.digest);
    assert_ne!(p.input.original.id, other.original.id);
    assert_eq!(
        f.prepare(Preparation { input: other, ..p }).await,
        Err(InputError::Conflict)
    );
    assert_eq!(
        f.prepare(Preparation {
            request: Uuid::new_v4().into(),
            ..p
        })
        .await,
        Err(InputError::Conflict)
    );
    let mut changed = p;
    changed.input.original.digest = Sha256Digest([0; 32]);
    assert_eq!(f.prepare(changed).await, Err(InputError::Conflict));
    changed = p;
    changed.input.original.id = other.original.id;
    assert_eq!(f.prepare(changed).await, Err(InputError::Conflict));
    changed = p;
    changed.input.history.generation = Uuid::new_v4().into();
    assert_eq!(f.prepare(changed).await, Err(InputError::HistoryChanged));
    assert_eq!(f.prepare(p).await, Ok(PENDING));
    assert_eq!(f.holds().await, 2);
}

#[tokio::test]
async fn a_new_generation_cannot_adopt_old_ids_and_another_profile_cannot_reuse_them() {
    let f = Fixture::start().await;
    let p = f.prep().await;
    assert_eq!(f.prepare(p).await, Ok(PENDING));
    let (grant, _, _, access) = bind_projects_input();
    let history = ProjectsHistory {
        generation: Uuid::new_v4().into(),
        ..f.history
    };
    let port = f.api.staging.loose_input(access, f.host.clone(), history);
    let caller = f.issuer.issue(f.profile);
    let input = port
        .resolve(&grant, &caller, p.input.selection)
        .await
        .unwrap();
    assert_eq!(
        port.prepare(&grant, &caller, Preparation { input, ..p })
            .await,
        Err(InputError::HistoryChanged)
    );
    let other = Uuid::new_v4().into();
    let selection = f.upload(other, NAME, TOOLPATH).await;
    let caller = f.issuer.issue(other);
    let input = f.port.resolve(&f.grant, &caller, selection).await.unwrap();
    assert_eq!(
        f.port
            .prepare(&f.grant, &caller, Preparation { input, ..p })
            .await,
        Err(InputError::Forbidden)
    );
    assert_eq!(f.holds().await, 2);
}

#[tokio::test]
async fn new_holds_require_eligible_verified_storage_at_preparation_time() {
    let f = Fixture::start().await;
    let p = f.prep().await;
    let selection = p.input.selection;
    assert_eq!(
        f.resolve(InputSelection {
            plate: Plate::Numbered(NonZeroU32::MIN),
            ..selection
        })
        .await,
        Err(InputError::UnsupportedInput)
    );
    let package = package(&[("Metadata/plate_7.gcode", TOOLPATH)]);
    let package = f.upload(f.profile, FILE_NAME, &package).await;
    assert_eq!(f.resolve(package).await, Err(InputError::UnsupportedInput));
    for size in [NonZeroU64::MIN, NonZeroU64::MAX] {
        let mut forged = p;
        forged.input.original.size = ByteCount(size);
        assert_eq!(f.prepare(forged).await, Err(InputError::Conflict));
    }
    let id = Uuid::from(p.input.original.id);
    lifecycle::discard(&f.api, f.profile.into(), id, true, 200).await;
    assert_eq!(f.prepare(p).await, Err(InputError::InputMissing));
    lifecycle::discard(&f.api, f.profile.into(), id, false, 200).await;
    overwrite_blob(
        &f.storage,
        &blob_key(TOOLPATH),
        ByteStream::from_static(b"damaged"),
    )
    .await;
    assert_eq!(f.prepare(p).await, Err(InputError::OriginalUnverified));
    assert_eq!(f.holds().await, 0);
}

#[tokio::test]
async fn failure_of_the_second_hold_rolls_back_the_first_and_retries_keep_bytes() {
    let f = Fixture::start().await;
    let p = f.prep().await;
    let (reject, restore) = if f.api.pool().postgres().is_some() {
        (
            "alter table project_production_references add constraint reject_execution check (input_request is null)",
            "alter table project_production_references drop constraint reject_execution",
        )
    } else {
        (
            "create trigger reject_execution before insert on project_production_references
             when new.input_request is not null
             begin select raise(abort, 'fixture rejects execution insert'); end",
            "drop trigger reject_execution",
        )
    };
    owner_sql!(f.api.pool(), sqlx::query(reject), execute).unwrap();
    assert_eq!(f.prepare(p).await, Err(InputError::Unavailable));
    assert_eq!(f.holds().await, 0);
    owner_sql!(f.api.pool(), sqlx::query(restore), execute).unwrap();
    assert_eq!(f.prepare(p).await, Ok(PENDING));
    owner_sql!(
        f.api.pool(),
        sqlx::query(
            "update project_artifacts set unused_since='2000-01-01T00:00:00.000000Z' where id=$1",
        )
        .bind(Uuid::from(p.input.original.id)),
        execute
    )
    .unwrap();
    f.api.cleanup.pass().await;
    let id = p.input.original.id.into();
    assert_eq!(
        get(&f.api, f.profile.into(), id, "/original")
            .await
            .bytes()
            .await
            .unwrap(),
        TOOLPATH
    );
    assert_eq!(f.prepare(p).await, Ok(PENDING));
    assert_eq!(f.holds().await, 2);
}

#[tokio::test]
async fn requests_can_add_independent_executions_but_closure_cannot_rearm_them() {
    let f = Fixture::start().await;
    let p = f.prep().await;
    let request_only = Preparation {
        execution: None,
        ..p
    };
    assert_eq!(
        f.prepare(request_only).await,
        Ok(Prepared {
            execution: None,
            ..PENDING
        })
    );
    assert_eq!(f.holds().await, 1);
    assert_eq!(f.prepare(p).await, Ok(PENDING));
    // The same UUID bits are valid in the two typed namespaces.
    let second = Preparation {
        execution: Some(Uuid::from(p.request).into()),
        ..p
    };
    assert_eq!(f.prepare(second).await, Ok(PENDING));
    owner_sql!(f.api.pool(),
        sqlx::query("update project_production_references set state='released' where input_id=$1 and input_request is null")
            .bind(Uuid::from(p.request)), execute).unwrap();
    for (state, execution) in [
        ("live", ExecutionState::Live),
        ("uncertain", ExecutionState::Uncertain),
        ("released", ExecutionState::Released),
        ("printed", ExecutionState::Printed),
    ] {
        let update = if f.api.pool().postgres().is_some() {
            "update project_production_references set state=$2::project_hold_state where input_id=$1 and input_request is not null"
        } else {
            "update project_production_references set state=$2 where input_id=$1 and input_request is not null"
        };
        owner_sql!(
            f.api.pool(),
            sqlx::query(update)
                .bind(p.execution.map(Uuid::from))
                .bind(state),
            execute
        )
        .unwrap();
        assert_eq!(
            f.prepare(p).await,
            Ok(Prepared {
                request: RequestState::Released,
                execution: Some(execution)
            })
        );
    }
    let new_execution = Preparation {
        execution: Some(Uuid::new_v4().into()),
        ..p
    };
    assert_eq!(f.prepare(new_execution).await, Err(InputError::Conflict));
    assert_eq!(
        f.prepare(second).await,
        Ok(Prepared {
            request: RequestState::Released,
            ..PENDING
        })
    );
    assert_eq!(f.holds().await, 3);
}
