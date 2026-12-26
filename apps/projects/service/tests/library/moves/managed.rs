use prism3d_contracts::storage::objects_v1::LocationId;
use prism3d_storage::registry::LocalRegistry;

use super::*;

#[path = "tiering.rs"]
mod tiering;
pub(crate) use tiering::save_policy;

struct ManagedMove {
    case: LibraryMove,
    dest: std::path::PathBuf,
    source: LocationId,
    registry: Arc<LocalRegistry>,
    storage_db: test_support::Postgres,
}

impl ManagedMove {
    async fn start() -> Self {
        Self::with_archive_quota(None).await
    }

    async fn with_archive_quota(quota: Option<u64>) -> Self {
        let root = tempfile::tempdir().unwrap();
        let base = root.path().canonicalize().unwrap();
        let dest = base.join("archive");
        let from = base.join("library");
        for path in [&from, &dest] {
            tokio::fs::create_dir(path).await.unwrap();
        }
        let roots = [("from".to_owned(), from), ("to".to_owned(), dest.clone())];
        let configured = serde_json::to_string(&BTreeMap::from(roots.clone())).unwrap();
        let storage_db = test_support::postgres().await;
        let mut registry = LocalRegistry::postgres(storage_db.pool.clone(), roots.into())
            .await
            .unwrap();
        if let Some(bytes) = quota {
            registry = registry.with_local_quota("to", bytes).unwrap();
        }
        let registry = Arc::new(registry);
        let source = registry.register("from", "Library").await.unwrap().id;
        let storage = project_service::ManagedStorage::from_registry(
            registry.installation().await.unwrap().lineage,
            registry.clone(),
            source,
        );
        let config =
            Config::from_lookup(|key| (key == "PROJECT_STORAGE_ROOTS").then(|| configured.clone()))
                .unwrap();
        let api = Api::start(config.with_managed_storage(storage)).await;
        let writer = Uuid::new_v4();
        let archive = Self::register_archive(&api, writer, source).await;
        let upload = local::upload(Uuid::new_v4(), source.into(), FILE_NAME, &fixture());
        let project = response_json(local::send(&api, writer, upload).await, 201).await;
        let case = LibraryMove {
            api,
            writer,
            project,
            archive,
            root,
        };
        Self {
            case,
            dest,
            source,
            registry,
            storage_db,
        }
    }

    async fn register_archive(api: &Api, writer: Uuid, source: LocationId) -> Value {
        let initial = settings::read(api, writer).await;
        assert_eq!(
            initial["locations"][0]["id"],
            Uuid::from(source).to_string()
        );
        assert_eq!(initial["locations"][0]["is_default"], true);
        let registered = settings::save(
            api,
            Some(writer),
            json!({
                "action":"add_filesystem", "name":"Archive", "root":"to",
                "revision":initial["revision"]
            }),
            200,
        )
        .await;
        registered["locations"]
            .as_array()
            .unwrap()
            .iter()
            .find(|loc| loc["name"] == "Archive")
            .unwrap()["id"]
            .clone()
    }
}

#[tokio::test]
async fn quota_exhaustion_mid_move_keeps_the_source_and_does_not_charge_twice() {
    // The original and each distinct part cost at least 4 KiB. Permit the
    // first copy but not the rest, without filling the host filesystem.
    let m = ManagedMove::with_archive_quota(Some(4096)).await;
    let case = &m.case;
    let archive = Uuid::parse_str(case.archive.as_str().unwrap()).unwrap();
    let mut first = None;
    for _ in 0..2 {
        case.move_to(case.writer, &case.project, &case.archive, 503)
            .await;
        let visible = case.detail(case.writer).await;
        assert_eq!(visible["location_id"], case.project["location_id"]);
        assert_eq!(
            visible["location_revision"],
            case.project["location_revision"]
        );
        assert_eq!(visible["revision_id"], case.project["revision_id"]);
        let original = originals::download(&case.api, case.writer, &visible).await;
        assert_eq!(original.bytes().await.unwrap().as_ref(), fixture());

        let copies: Vec<(Uuid, i64, i64)> = sqlx::query_as(
            "select w.object_id, l.charged_bytes, l.pending_bytes
             from storage_locations l join storage_writes w on w.location_id = l.id
             where l.id = $1",
        )
        .bind(archive)
        .fetch_all(&m.storage_db.pool)
        .await
        .unwrap();
        assert_eq!(copies.len(), 1);
        let id = *first.get_or_insert(copies[0].0);
        assert_eq!(copies, [(id, 4096, 0)]);
    }
}

#[tokio::test]
async fn managed_move_keeps_originals_and_never_falls_back_after_the_switch() {
    let m = ManagedMove::start().await;
    let case = &m.case;
    let writer = case.writer;
    let other = local::upload(Uuid::new_v4(), m.source.into(), FILE_NAME, &fixture());
    let shared = response_json(local::send(&case.api, writer, other).await, 201).await;
    let started = originals::download(&case.api, writer, &case.project).await;
    let moved = case
        .move_to(writer, &case.project, &case.archive, 200)
        .await;
    assert_eq!(moved["id"], case.project["id"]);
    assert_eq!(moved["revision_id"], case.project["revision_id"]);
    assert_eq!(moved["location_id"], case.archive);
    assert_eq!(started.bytes().await.unwrap().as_ref(), fixture());
    let online = originals::download(&case.api, writer, &moved).await;
    assert_eq!(online.bytes().await.unwrap().as_ref(), fixture());

    let parked = m.dest.with_extension("offline");
    tokio::fs::rename(&m.dest, &parked).await.unwrap();
    tokio::fs::create_dir(&m.dest).await.unwrap();
    let download = originals::download(&case.api, writer, &moved).await;
    assert_eq!(download.status(), 503);
    let remaining = originals::download(&case.api, writer, &shared).await;
    assert_eq!(remaining.bytes().await.unwrap().as_ref(), fixture());
    tokio::fs::remove_dir(&m.dest).await.unwrap();
    tokio::fs::rename(&parked, &m.dest).await.unwrap();
    let recovered = originals::download(&case.api, writer, &moved).await;
    assert_eq!(recovered.bytes().await.unwrap().as_ref(), fixture());
}

#[tokio::test]
async fn wrong_managed_destination_does_not_switch_the_original_reference() {
    let m = ManagedMove::start().await;
    let case = &m.case;
    let parked = m.dest.with_extension("offline");
    tokio::fs::rename(&m.dest, parked).await.unwrap();
    tokio::fs::create_dir(&m.dest).await.unwrap();

    case.move_to(case.writer, &case.project, &case.archive, 503)
        .await;
    let visible = case.detail(case.writer).await;
    assert_eq!(visible["location_id"], case.project["location_id"]);
    assert_eq!(visible["revision_id"], case.project["revision_id"]);
    let original = originals::download(&case.api, case.writer, &visible).await;
    assert_eq!(original.bytes().await.unwrap().as_ref(), fixture());
}

#[tokio::test]
async fn omitting_storage_after_binding_cannot_reopen_the_library_in_legacy_mode() {
    let m = ManagedMove::start().await;
    let error = project_service::start_database(
        &m.case.api.database.database,
        "127.0.0.1:0".parse().unwrap(),
        Config::default(),
    )
    .await
    .err()
    .unwrap();
    assert!(matches!(
        error,
        project_service::StartError::ManagedStorage(
            project_service::ManagedStorageBindError::History
        )
    ));
}
