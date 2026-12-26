use prism3d_contracts::storage::objects_v1::{Operation, ReleaseRequest, WriteId, WriteRequest};
use prism3d_storage::registry::LocalRegistry;
use sea_query::{Expr, ExprTrait, Query};
use sha2::{Digest, Sha256};
use sqlx::sqlite::SqlitePoolOptions;

use super::*;
use crate::database::{Engine, expressions::uuid, query_tx};
use crate::test_database::{TestDatabase, database, sql};

mod restore;

struct Library {
    _directory: tempfile::TempDir,
    _database: TestDatabase,
    _storage_postgres: Option<test_support::Postgres>,
    storage: ManagedStorage,
    projects: Pool,
    location: LocationId,
}

impl Library {
    async fn fresh() -> Self {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path().canonicalize().unwrap();
        let database = database().await;
        let projects = database.pool.clone();
        let roots = [("local".into(), root)].into();
        let (registry, storage_postgres) = match projects.engine() {
            Engine::Postgres => {
                let storage = test_support::postgres().await;
                let registry = LocalRegistry::postgres(storage.pool.clone(), roots)
                    .await
                    .unwrap();
                (registry, Some(storage))
            }
            Engine::Sqlite => {
                let storage = SqlitePoolOptions::new()
                    .max_connections(1)
                    .connect("sqlite::memory:")
                    .await
                    .unwrap();
                (LocalRegistry::sqlite(storage, roots).await.unwrap(), None)
            }
        };
        let registry = Arc::new(registry);
        let location = registry.register("local", "Library").await.unwrap().id;
        let storage = ManagedStorage::from_registry(Uuid::new_v4(), registry, location);
        ManagedStorage::bind(&projects, Some(&storage))
            .await
            .unwrap();
        Self {
            _directory: directory,
            _database: database,
            _storage_postgres: storage_postgres,
            storage,
            projects,
            location,
        }
    }

    async fn claim(&self, bytes: &[u8]) -> WriteRequest {
        let intent = store::claim(&self.projects, self.location, descriptor(bytes))
            .await
            .unwrap();
        let request = intent.request;
        assert_eq!(
            self.storage
                .port
                .reserve(&self.storage.grant, request)
                .await,
            Ok(WriteStatus::Reserved)
        );
        request
    }

    async fn stage(&self, id: WriteId, bytes: &[u8]) {
        self.storage
            .port
            .stage(&self.storage.grant, id, &mut Source(bytes))
            .await
            .unwrap();
    }

    async fn verify(&self, id: WriteId) {
        self.storage
            .port
            .verify(&self.storage.grant, id)
            .await
            .unwrap();
    }

    async fn publish(&self, id: WriteId) -> ObjectRef {
        self.storage
            .port
            .publish(&self.storage.grant, id)
            .await
            .unwrap()
    }

    async fn reconcile(&self, content: Content) -> Result<ObjectRef, Error> {
        // An exact, already staged retry has no new upload body.
        self.storage
            .put(&self.projects, self.location, content, &mut Source(&[]))
            .await
    }
}

struct Source<'a>(&'a [u8]);

impl ByteStream for Source<'_> {
    fn read<'a>(&'a mut self, buffer: &'a mut [u8]) -> Operation<'a, usize> {
        Box::pin(async move {
            let (bytes, left) = self.0.split_at(self.0.len().min(buffer.len()));
            buffer[..bytes.len()].copy_from_slice(bytes);
            self.0 = left;
            Ok(bytes.len())
        })
    }
}

fn descriptor(bytes: &[u8]) -> Content {
    Content {
        bytes: bytes.len() as u64,
        sha256: Sha256::digest(bytes).into(),
    }
}

#[tokio::test]
async fn a_fresh_storage_port_cannot_adopt_pre_milestone_library_metadata() {
    let f = Library::fresh().await;
    let legacy = database().await;
    let projects = &legacy.pool;
    let old = Uuid::new_v4();
    sql!(
        projects,
        query,
        "insert into project_storage_locations (id,name,kind) values ($1,'Prior Library','deployment')",
        [old],
        execute
    )
    .unwrap();
    assert!(matches!(
        ManagedStorage::bind(projects, Some(&f.storage)).await,
        Err(BindError::LegacyLibrary)
    ));
    let ids: Vec<Uuid> = sql!(
        projects,
        query_scalar,
        "select id from project_storage_locations",
        [],
        fetch_all
    )
    .unwrap();
    assert_eq!(ids, vec![old]);
}

#[tokio::test]
async fn a_write_retry_cannot_change_the_size_recorded_for_the_same_digest() {
    let f = Library::fresh().await;
    let content = descriptor(b"original document");
    let first = store::claim(&f.projects, f.location, content)
        .await
        .unwrap();
    let conflicting = Content {
        bytes: content.bytes - 1,
        ..content
    };
    assert!(matches!(
        store::claim(&f.projects, f.location, conflicting).await,
        Err(Error::Evidence)
    ));
    let replay = store::claim(&f.projects, f.location, content)
        .await
        .unwrap();
    assert_eq!(replay.request, first.request);
    assert_eq!(replay.object, None);
}

#[tokio::test]
async fn a_domain_link_with_the_wrong_logical_size_cannot_open_a_published_object() {
    let f = Library::fresh().await;
    let bytes = b"original document";
    let expected = descriptor(bytes);
    f.storage
        .put(&f.projects, f.location, expected, &mut Source(bytes))
        .await
        .unwrap();
    let changed = Content {
        bytes: expected.bytes - 1,
        ..expected
    };
    assert!(matches!(
        f.storage.reference(&f.projects, f.location, changed).await,
        Err(Error::Evidence)
    ));
    assert_eq!(
        f.storage
            .reference(&f.projects, f.location, expected)
            .await
            .unwrap()
            .content,
        expected
    );
}

#[tokio::test]
async fn projects_can_reconcile_an_interrupted_verified_write_and_a_lost_publication_reply() {
    let f = Library::fresh().await;
    let staged = b"complete stage";
    let verified = b"verified candidate";
    let published = b"published candidate";
    let first = f.claim(staged).await;
    let second = f.claim(verified).await;
    let third = f.claim(published).await;
    f.stage(first.id, staged).await;
    f.stage(second.id, verified).await;
    f.stage(third.id, published).await;
    f.verify(second.id).await;
    f.verify(third.id).await;
    let saved = f.publish(third.id).await;

    for request in [first, second, third] {
        assert!(matches!(
            store::reference(&f.projects, f.location, request.content.sha256).await,
            Err(Error::Evidence)
        ));
        let recovered = f.reconcile(request.content).await.unwrap();
        assert_eq!(recovered, f.publish(request.id).await);
        let selected = f
            .storage
            .reference(&f.projects, f.location, request.content)
            .await
            .unwrap();
        assert_eq!(selected, recovered);
    }
    assert_eq!(f.reconcile(third.content).await.unwrap(), saved);
}

#[tokio::test]
async fn projects_cannot_recreate_an_abandoned_or_translate_a_released_reference() {
    let f = Library::fresh().await;
    let abandoned = f.claim(b"abandoned write").await;
    f.storage
        .port
        .abandon(&f.storage.grant, abandoned.id)
        .await
        .unwrap();
    assert!(matches!(
        f.reconcile(abandoned.content).await,
        Err(Error::Evidence)
    ));
    assert_eq!(
        f.storage
            .port
            .write_status(&f.storage.grant, abandoned.id)
            .await,
        Ok(WriteStatus::Abandoned)
    );

    let bytes = b"owner history diverged";
    let request = f.claim(bytes).await;
    f.stage(request.id, bytes).await;
    f.verify(request.id).await;
    let reference = f.publish(request.id).await;
    f.storage
        .port
        .release(
            &f.storage.grant,
            ReleaseRequest {
                id: Uuid::new_v4().into(),
                reference,
            },
        )
        .await
        .unwrap();
    assert!(matches!(
        f.reconcile(request.content).await,
        Err(Error::Storage(StorageError::Missing))
    ));
    assert!(matches!(
        store::reference(&f.projects, f.location, request.content.sha256).await,
        Err(Error::Evidence)
    ));
}

#[tokio::test]
async fn projects_keeps_an_unconfirmed_release_intent_and_will_not_replace_it() {
    let f = Library::fresh().await;
    let content = descriptor(b"last reference");
    let reference = f
        .storage
        .put(
            &f.projects,
            f.location,
            content,
            &mut Source(b"last reference"),
        )
        .await
        .unwrap();
    let key = serde_json::from_value(serde_json::json!(hex::encode(content.sha256))).unwrap();
    // Reconcile a Projects journal whose corresponding Storage history
    // contains a different terminal receipt, rather than inventing success.
    f.storage
        .port
        .release(
            &f.storage.grant,
            ReleaseRequest {
                id: Uuid::new_v4().into(),
                reference,
            },
        )
        .await
        .unwrap();
    let mut tx = f.projects.begin().await.unwrap();
    ManagedStorage::queue_release(&mut tx, f.location.into(), [key])
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let saved = store::releases(&f.projects).await.unwrap();
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].reference, reference);
    f.storage.replay_releases(&f.projects).await.unwrap();
    assert_eq!(store::releases(&f.projects).await.unwrap(), saved);
}

#[tokio::test]
async fn rolling_back_the_last_unlink_keeps_the_exact_managed_reference() {
    let f = Library::fresh().await;
    let bytes = b"still linked after rollback";
    let content = descriptor(bytes);
    let reference = f
        .storage
        .put(&f.projects, f.location, content, &mut Source(bytes))
        .await
        .unwrap();
    let key = serde_json::from_value(serde_json::json!(hex::encode(content.sha256))).unwrap();
    let mut tx = f.projects.begin().await.unwrap();
    ManagedStorage::queue_release(&mut tx, f.location.into(), [key])
        .await
        .unwrap();
    tx.rollback().await.unwrap();

    assert_eq!(store::releases(&f.projects).await.unwrap(), []);
    f.storage.replay_releases(&f.projects).await.unwrap();
    assert_eq!(f.reconcile(content).await.unwrap(), reference);
}

#[tokio::test]
async fn a_page_of_unconfirmed_releases_does_not_starve_a_later_valid_release() {
    let f = Library::fresh().await;
    let bytes = b"unlinked managed bytes";
    let content = descriptor(bytes);
    let reference = f
        .storage
        .put(&f.projects, f.location, content, &mut Source(bytes))
        .await
        .unwrap();
    let blocked: Vec<_> = (1..=128).map(Uuid::from_u128).collect();
    let key: BlobKey =
        serde_json::from_value(serde_json::json!(hex::encode(content.sha256))).unwrap();
    let mut tx = f.projects.begin().await.unwrap();
    let mut seed = Query::insert();
    seed.into_table("project_managed_releases")
        .columns(["id", "object_id", "digest", "size"]);
    for &id in &blocked {
        seed.values_panic([
            Expr::val(id),
            uuid(tx.engine()),
            Expr::val(content.sha256.to_vec()),
            Expr::val(i64::try_from(content.bytes).unwrap()),
        ]);
    }
    query_tx!(&mut tx, seed, query_with, execute).unwrap();
    ManagedStorage::queue_release(&mut tx, f.location.into(), [key])
        .await
        .unwrap();
    let valid = Uuid::from_u128(u128::MAX);
    let identify = Query::update()
        .table("project_managed_releases")
        .value("id", valid)
        .and_where(Expr::col("object_id").eq(Uuid::from(reference.object)))
        .take();
    query_tx!(&mut tx, identify, query_with, execute).unwrap();
    tx.commit().await.unwrap();

    let range = ByteRange {
        offset: 0,
        length: content.bytes,
    };
    f.storage.replay_releases(&f.projects).await.unwrap();
    assert!(f.storage.open(reference, range).await.is_ok());
    f.storage.replay_releases(&f.projects).await.unwrap();
    assert!(matches!(
        f.storage.open(reference, range).await,
        Err(Error::Storage(StorageError::Missing))
    ));
    let remaining: Vec<Uuid> = sql!(
        &f.projects,
        query_scalar,
        "select id from project_managed_releases order by id",
        [],
        fetch_all
    )
    .unwrap();
    assert_eq!(remaining, blocked);
}
