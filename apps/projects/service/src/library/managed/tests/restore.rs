//! Reopen a real, older image of one database while the other stays current.
//! These are deliberately inconsistent test histories, not a backup recipe.

use std::path::{Path, PathBuf};

use sqlx::SqlitePool;
use sqlx::sqlite::SqliteConnectOptions;

use super::*;
use crate::Database;

const ORIGINAL: &[u8] = b"immutable original";

struct Catalog {
    pool: SqlitePool,
    roots: BTreeMap<String, PathBuf>,
    storage: ManagedStorage,
    location: LocationId,
}

impl Catalog {
    async fn fresh(directory: &Path) -> Self {
        let root = directory.canonicalize().unwrap().join("library");
        tokio::fs::create_dir(&root).await.unwrap();
        let roots = BTreeMap::from([("local".into(), root)]);
        let options = SqliteConnectOptions::new()
            .filename(directory.join("storage.db"))
            .create_if_missing(true);
        let pool = SqlitePool::connect_with(options).await.unwrap();
        let registry = LocalRegistry::sqlite(pool.clone(), roots.clone())
            .await
            .unwrap();
        let installation = registry.installation().await.unwrap();
        let location = installation.initial;
        registry
            .initialize_fresh_local(location, "local", "Library")
            .await
            .unwrap();
        let storage =
            ManagedStorage::from_registry(installation.lineage, Arc::new(registry), location);
        Self {
            pool,
            roots,
            storage,
            location,
        }
    }

    async fn reopen(&self, path: &Path) -> ManagedStorage {
        let pool = SqlitePool::connect_with(SqliteConnectOptions::new().filename(path))
            .await
            .unwrap();
        let registry = LocalRegistry::sqlite(pool, self.roots.clone())
            .await
            .unwrap();
        let saved = registry.installation().await.unwrap();
        assert_eq!(saved.lineage, self.storage.lineage);
        assert_eq!(saved.initial, self.location);
        ManagedStorage::from_registry(saved.lineage, Arc::new(registry), saved.initial)
    }
}

async fn image(pool: &SqlitePool, path: &Path) {
    sqlx::query("vacuum into ?")
        .bind(path.to_str().unwrap())
        .execute(pool)
        .await
        .unwrap();
}

async fn unlink(projects: &Pool, location: LocationId) -> ReleaseRequest {
    let digest = hex::encode(descriptor(ORIGINAL).sha256);
    let key = serde_json::from_value(serde_json::json!(digest)).unwrap();
    let mut tx = projects.begin().await.unwrap();
    ManagedStorage::queue_release(&mut tx, location.into(), [key])
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let [request] = store::releases(projects).await.unwrap().try_into().unwrap();
    request
}

#[tokio::test]
async fn restoring_projects_before_unlink_cannot_republish_a_released_original() {
    let temp = tempfile::tempdir().unwrap();
    let catalog = Catalog::fresh(temp.path()).await;
    let storage = &catalog.storage;
    let location = catalog.location;
    let current = Pool::connect(&Database::Sqlite(temp.path().join("current.db")))
        .await
        .unwrap();
    ManagedStorage::bind(&current, Some(storage)).await.unwrap();
    let content = descriptor(ORIGINAL);
    let reference = storage
        .put(&current, location, content, &mut Source(ORIGINAL))
        .await
        .unwrap();
    let older = temp.path().join("older.db");
    let matching = temp.path().join("matching.db");
    // No writers run between these two images.
    image(current.sqlite().unwrap(), &older).await;
    image(&catalog.pool, &matching).await;
    let release = unlink(&current, location).await;
    assert_eq!(release.reference, reference);
    storage.replay_releases(&current).await.unwrap();
    assert_eq!(store::releases(&current).await.unwrap(), []);

    let restored = Pool::connect(&Database::Sqlite(older)).await.unwrap();
    ManagedStorage::bind(&restored, Some(storage))
        .await
        .unwrap();
    // The stale link still names the same publication. Even a full upload
    // body is not permission to replace it or reopen its historical receipt.
    assert!(matches!(
        storage
            .put(&restored, location, content, &mut Source(ORIGINAL))
            .await,
        Err(Error::Storage(StorageError::Missing))
    ));
    assert_eq!(
        storage
            .reference(&restored, location, content)
            .await
            .unwrap(),
        reference
    );
    assert_eq!(store::releases(&restored).await.unwrap(), []);
    let charges: (i64, i64) =
        sqlx::query_as("select charged_bytes, pending_bytes from storage_locations")
            .fetch_one(&catalog.pool)
            .await
            .unwrap();
    assert_eq!(charges, (4096, 0));
    // Reuniting the matching histories must recover the exact original
    // through the owner port, not a guessed candidate path.
    let recovered = catalog.reopen(&matching).await;
    ManagedStorage::bind(&restored, Some(&recovered))
        .await
        .unwrap();
    let range = ByteRange {
        offset: 0,
        length: content.bytes,
    };
    let mut reader = recovered.open(reference, range).await.unwrap();
    let mut bytes = [0; ORIGINAL.len()];
    assert_eq!(reader.read(&mut bytes).await.unwrap(), ORIGINAL.len());
    assert_eq!(&bytes, ORIGINAL);
}

#[tokio::test]
async fn restoring_storage_before_publication_cannot_acknowledge_a_later_unlink() {
    let owner = database().await;
    let temp = tempfile::tempdir().unwrap();
    let catalog = Catalog::fresh(temp.path()).await;
    let current = &catalog.storage;
    let location = catalog.location;
    ManagedStorage::bind(&owner.pool, Some(current))
        .await
        .unwrap();
    let older = temp.path().join("older.db");
    image(&catalog.pool, &older).await;

    let reference = current
        .put(
            &owner.pool,
            location,
            descriptor(ORIGINAL),
            &mut Source(ORIGINAL),
        )
        .await
        .unwrap();
    let release = unlink(&owner.pool, location).await;
    assert_eq!(release.reference, reference);
    let stale = catalog.reopen(&older).await;
    ManagedStorage::bind(&owner.pool, Some(&stale))
        .await
        .unwrap();
    stale.replay_releases(&owner.pool).await.unwrap();
    assert_eq!(store::releases(&owner.pool).await.unwrap(), [release]);

    // Simulate losing the reply after the matching catalog commits release.
    current.port.release(&current.grant, release).await.unwrap();
    current.replay_releases(&owner.pool).await.unwrap();
    assert_eq!(store::releases(&owner.pool).await.unwrap(), []);
    assert!(matches!(
        current
            .open(
                reference,
                ByteRange {
                    offset: 0,
                    length: 0
                }
            )
            .await,
        Err(Error::Storage(StorageError::Missing))
    ));
}
