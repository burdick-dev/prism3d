use std::sync::atomic::Ordering;

use prism3d_storage::registry::LocalRegistry;
use sea_query::{Expr, ExprTrait, Query};
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};

use super::*;
use crate::database::query_pool;
use crate::printers::timelapses::{fixtures, media::Video};
use crate::startup_tests::{IdentityFixture, listener, test_ports};
use crate::test_database::Database;
use crate::{Equipment, Runtime};

mod lifecycle;
pub(super) mod moves;

pub(in crate::printers::timelapses) struct Registry {
    pub(super) dir: tempfile::TempDir,
}

impl Registry {
    pub(in crate::printers::timelapses) fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("media")).unwrap();
        std::fs::create_dir(dir.path().join("archive")).unwrap();
        Self { dir }
    }

    async fn connect_without_enrollment(&self, quota: u64) -> Arc<LocalRegistry> {
        let pool = SqlitePoolOptions::new()
            .connect_with(
                SqliteConnectOptions::new()
                    .filename(self.dir.path().join("storage.sqlite"))
                    .create_if_missing(true),
            )
            .await
            .unwrap();
        let root = self.dir.path().canonicalize().unwrap().join("media");
        let archive = self.dir.path().join("archive").canonicalize().unwrap();
        let registry = LocalRegistry::sqlite(
            pool,
            [("clips".into(), root), ("archive".into(), archive)].into(),
        )
        .await
        .unwrap()
        .with_local_quota("clips", quota)
        .unwrap();
        Arc::new(registry)
    }

    pub(super) async fn connect(&self, quota: u64) -> Arc<LocalRegistry> {
        let registry = self.connect_without_enrollment(quota).await;
        let id = registry.installation().await.unwrap().initial;
        registry
            .initialize_fresh_local(id, "clips", "Clips")
            .await
            .unwrap();
        registry
    }

    pub(in crate::printers::timelapses) async fn bind(
        &self,
        pool: &Pool,
        quota: u64,
    ) -> ClipStorage {
        let registry = self.connect(quota).await;
        let installation = registry.installation().await.unwrap();
        let storage = ClipStorage::new(installation.lineage, installation.initial, |access| {
            Arc::new(registry.owned_objects(access))
        });
        ClipStorage::bind(pool, Some(&storage)).await.unwrap();
        storage
    }
}

pub(in crate::printers::timelapses) async fn link(
    pool: &Pool,
    clip: Uuid,
) -> (Uuid, Option<Vec<u8>>, Option<Uuid>) {
    let stmt = Query::select()
        .columns(["revision", "video", "media_id"])
        .from("timelapses")
        .and_where(Expr::col("id").eq(clip))
        .take();
    query_pool!(pool, stmt, query_as_with, fetch_one).unwrap()
}

pub(in crate::printers::timelapses) async fn read(
    pool: &Pool,
    storage: &ClipStorage,
    clip: Uuid,
) -> Vec<u8> {
    let video = Video::find(pool, clip).await.unwrap().unwrap();
    let range = 0..video.size;
    let mut reader = video
        .open(pool.clone(), Some(storage), range)
        .await
        .unwrap();
    let mut bytes = Vec::new();
    while let Some(chunk) = reader.next().await.unwrap() {
        bytes.extend(chunk);
    }
    bytes
}

#[tokio::test]
async fn upgrading_the_schema_preserves_existing_clips_until_explicit_migration() {
    let dir = tempfile::tempdir().unwrap();
    let pool = Pool::connect(None, &dir.path().join("machines.sqlite"))
        .await
        .unwrap();
    sqlx::migrate!("./migrations/sqlite")
        .run_to(2, pool.sqlite().unwrap())
        .await
        .unwrap();
    verify_upgrade(&pool).await;

    let postgres = test_support::postgres().await;
    sqlx::migrate!("./migrations/postgres")
        .run_to(2, &postgres.pool)
        .await
        .unwrap();
    verify_upgrade(&Pool::Postgres(postgres.pool.clone())).await;
}

async fn verify_upgrade(pool: &Pool) {
    let (clip, revision) = fixtures::clip(pool, b"pre-existing video").await;
    pool.migrate().await.unwrap();
    ClipStorage::bind(pool, None).await.unwrap();
    let disk = Registry::new();
    let storage = disk.bind(pool, 4096).await;
    assert_eq!(
        link(pool, clip).await,
        (revision, Some(b"pre-existing video".to_vec()), None)
    );
    assert_eq!(storage.migrate_inline(pool).await.unwrap(), 1);
    assert_eq!(read(pool, &storage, clip).await, b"pre-existing video");
    let (current, inline, object) = link(pool, clip).await;
    assert_eq!((current, inline), (revision, None));
    assert_ne!(object.unwrap(), clip);
}

#[tokio::test]
async fn migration_preserves_the_admin_link_and_ranges_after_restart_without_inline_fallback() {
    let db = Database::new().await;
    let data = [0, 0xff, 0x5a, 0x80, 0x44];
    let (id, revision) = fixtures::clip(&db.pool, &data).await;
    let disk = Registry::new();
    let storage = disk.bind(&db.pool, 4096).await;
    assert_eq!(storage.migrate_inline(&db.pool).await.unwrap(), 1);
    let saved = link(&db.pool, id).await;
    assert_eq!((saved.0, saved.1), (revision, None));
    let object = saved.2.unwrap();
    drop(storage);
    db.pool.migrate().await.unwrap();
    let storage = disk.bind(&db.pool, 4096).await;
    assert_eq!(storage.migrate_inline(&db.pool).await.unwrap(), 0);
    assert_eq!(link(&db.pool, id).await, (revision, None, Some(object)));
    let identity = Arc::new(IdentityFixture::default());
    let equipment = Equipment::configured(disk.dir.path(), "off").unwrap();
    let runtime = Runtime::initialize_with_storage(
        test_ports(&db.pool, identity.clone()),
        equipment,
        Some(Arc::new(storage)),
    )
    .await
    .unwrap();
    let (base, task) = listener(runtime.routes()).await;
    let url =
        format!("{base}/api/printers/timelapses/{id}/video?revision={revision}&download=true");
    let client = reqwest::Client::new();
    assert_eq!(client.get(&url).send().await.unwrap().status(), 401);
    identity.admin.store(true, Ordering::SeqCst);
    let response = client
        .get(&url)
        .header("Range", "bytes=1-3")
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 206);
    assert_eq!(response.headers()["content-range"], "bytes 1-3/5");
    assert_eq!(response.bytes().await.unwrap().as_ref(), &data[1..4]);
    let full = client.get(&url).send().await.unwrap();
    assert_eq!(full.status(), 200);
    assert_eq!(full.bytes().await.unwrap().as_ref(), data);
    let private_url = format!("{base}/api/printers/timelapses/{object}/video");
    assert_eq!(client.get(private_url).send().await.unwrap().status(), 404);
    let root = disk.dir.path().join("media");
    std::fs::rename(&root, disk.dir.path().join("offline")).unwrap();
    std::fs::create_dir(&root).unwrap();
    assert_eq!(client.get(&url).send().await.unwrap().status(), 503);
    assert_eq!(std::fs::read_dir(root).unwrap().count(), 0);
    task.abort();
}

#[tokio::test]
async fn a_full_destination_preserves_inline_bytes_and_an_active_edit_is_not_migrated() {
    let db = Database::new().await;
    let (id, revision) = fixtures::clip(&db.pool, b"original").await;
    let (busy, other) = fixtures::clip(&db.pool, b"editing").await;
    fixtures::render(&db.pool, busy, "running", 50, None).await;
    let disk = Registry::new();
    let full = disk.bind(&db.pool, 1).await;
    assert!(matches!(
        full.migrate_inline(&db.pool).await,
        Err(ClipStorageError::Storage(StorageError::Capacity))
    ));
    assert_eq!(
        link(&db.pool, id).await,
        (revision, Some(b"original".to_vec()), None)
    );
    assert_eq!(read(&db.pool, &full, id).await, b"original");
    drop(full);
    let storage = disk.bind(&db.pool, 4096).await;
    assert_eq!(storage.migrate_inline(&db.pool).await.unwrap(), 1);
    assert_eq!(read(&db.pool, &storage, id).await, b"original");
    assert_eq!(
        link(&db.pool, busy).await,
        (other, Some(b"editing".to_vec()), None)
    );
}

#[tokio::test]
async fn a_lost_publication_reply_reuses_the_same_object_even_with_a_new_default() {
    let db = Database::new().await;
    let (clip, revision) = fixtures::clip(&db.pool, b"exact").await;
    let disk = Registry::new();
    let storage = disk.bind(&db.pool, 4096).await;
    let selection = Selection {
        clip,
        revision,
        purpose: Purpose::Migrate,
    };
    let (published, _) = storage
        .put(&db.pool, selection, b"exact".to_vec())
        .await
        .unwrap();
    assert_eq!(
        link(&db.pool, clip).await,
        (revision, Some(b"exact".to_vec()), None)
    );
    drop(storage);
    let mut restored = disk.bind(&db.pool, 4096).await;
    restored.location = Uuid::new_v4().into();
    assert_eq!(restored.migrate_inline(&db.pool).await.unwrap(), 1);
    assert_eq!(
        link(&db.pool, clip).await,
        (revision, None, Some(published.reference.object.into()))
    );
    assert_eq!(read(&db.pool, &restored, clip).await, b"exact");
}

#[tokio::test]
async fn an_inline_change_during_copy_rolls_back_the_link_and_blocks_different_bytes_on_retry() {
    let db = Database::new().await;
    let (clip, revision) = fixtures::clip(&db.pool, b"first").await;
    let disk = Registry::new();
    let storage = disk.bind(&db.pool, 8192).await;
    let selection = Selection {
        clip,
        revision,
        purpose: Purpose::Migrate,
    };
    let (publication, original) = storage
        .put(&db.pool, selection, b"first".to_vec())
        .await
        .unwrap();
    let update = Query::update()
        .table("timelapses")
        .value("video", b"other".to_vec())
        .and_where(Expr::col("id").eq(clip))
        .take();
    query_pool!(&db.pool, update, query_with, execute).unwrap();
    assert!(matches!(
        store::switch_inline(&db.pool, publication, original).await,
        Err(sqlx::Error::RowNotFound)
    ));
    assert!(matches!(
        storage.migrate_inline(&db.pool).await,
        Err(ClipStorageError::Journal(sqlx::Error::RowNotFound))
    ));
    assert_eq!(
        link(&db.pool, clip).await,
        (revision, Some(b"other".to_vec()), None)
    );
}

#[tokio::test]
async fn a_released_historical_receipt_cannot_replace_a_readable_database_copy() {
    use prism3d_contracts::storage::objects_v1::ReleaseRequest;

    let db = Database::new().await;
    let (clip, revision) = fixtures::clip(&db.pool, b"original").await;
    let disk = Registry::new();
    let storage = disk.bind(&db.pool, 8192).await;
    let selection = Selection {
        clip,
        revision,
        purpose: Purpose::Migrate,
    };
    let (published, _) = storage
        .put(&db.pool, selection, b"original".to_vec())
        .await
        .unwrap();
    let release = ReleaseRequest {
        id: Uuid::new_v4().into(),
        reference: published.reference,
    };
    storage.port.release(&storage.grant, release).await.unwrap();
    assert!(matches!(
        storage.migrate_inline(&db.pool).await,
        Err(ClipStorageError::Storage(StorageError::Missing))
    ));
    assert_eq!(
        link(&db.pool, clip).await,
        (revision, Some(b"original".to_vec()), None)
    );
}

#[tokio::test]
async fn a_bound_history_cannot_restart_inline_or_with_an_unrelated_registry() {
    let db = Database::new().await;
    let disk = Registry::new();
    let mut storage = disk.bind(&db.pool, 4096).await;
    assert!(matches!(
        ClipStorage::bind(&db.pool, None).await,
        Err(sqlx::Error::Protocol(_))
    ));
    storage.lineage = Uuid::new_v4();
    assert!(matches!(
        storage.migrate_inline(&db.pool).await,
        Err(ClipStorageError::Journal(sqlx::Error::Protocol(_)))
    ));
}
