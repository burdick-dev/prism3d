use std::sync::Arc;

use sqlx::{SqlitePool, migrate::Migrator, sqlite::SqliteConnectOptions};
use tokio::sync::Mutex;

use super::*;
use crate::{Database, Schema};

static MIGRATIONS: Migrator = sqlx::migrate!("tests/fixtures");

fn directory() -> tempfile::TempDir {
    let mut builder = tempfile::Builder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(fs::Permissions::from_mode(0o700));
    }
    builder.tempdir().unwrap()
}

async fn limited(root: &Path) -> Files {
    let files = Files {
        _lease: Arc::new(Arc::new(Mutex::new(())).lock_owned().await),
        root: root.to_owned(),
        path: root.join("output.image"),
        scratch: root.join("output.partial"),
        limit: 1,
    };
    files.start().await.unwrap();
    files
}

async fn rejects_oversize(db: Database) {
    let root = directory();
    let files = limited(root.path()).await;
    let schema = Schema {
        module: Module::Host,
        tables: &["_sqlx_migrations", "sample"],
        sequences: &[],
        inventory: None,
    };
    assert_eq!(
        db.export(&schema, files.clone()).await,
        Err(SnapshotError::ExportFailed)
    );
    assert!(!files.path.exists());
    files.release().await.unwrap();
    assert_eq!(root.path().read_dir().unwrap().count(), 0);
}

#[tokio::test]
async fn bounded_exports_never_publish_a_prefix() {
    let root = directory();
    let db = SqlitePool::connect_with(
        SqliteConnectOptions::new()
            .filename(root.path().join("source.sqlite"))
            .create_if_missing(true),
    )
    .await
    .unwrap();
    MIGRATIONS.run(&db).await.unwrap();
    rejects_oversize(Database::sqlite(&db, &MIGRATIONS)).await;
    let db = test_support::postgres().await;
    MIGRATIONS.run(&db.pool).await.unwrap();
    rejects_oversize(Database::postgres(&db.pool, &MIGRATIONS)).await;
}

#[tokio::test]
async fn an_oversized_partial_cannot_be_sealed_or_left_behind_after_release() {
    let root = directory();
    let files = limited(root.path()).await;
    fs::write(&files.scratch, [0u8; 2]).unwrap();
    assert_eq!(
        files.seal(Uuid::new_v4()).await,
        Err(SnapshotError::ExportFailed)
    );
    files.release().await.unwrap();
    assert_eq!(root.path().read_dir().unwrap().count(), 0);
}

#[tokio::test]
async fn a_failed_read_is_not_reported_as_a_successful_eof() {
    let root = directory();
    let write_only = create(&root.path().join("unreadable")).unwrap();
    let mut reader = Reader(tokio::fs::File::from_std(write_only));
    assert_eq!(
        reader.read(&mut [0; 1]).await,
        Err(SnapshotError::Unverified)
    );
}
