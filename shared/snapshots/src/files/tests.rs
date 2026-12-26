use std::fs;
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

impl Files {
    pub(crate) async fn for_test(root: &Path, limit: u64) -> Self {
        let root = root.canonicalize().unwrap();
        Self {
            _lease: Arc::new(Arc::new(Mutex::new(())).lock_owned().await),
            path: root.join("output.image"),
            scratch: root.join("output.partial"),
            root,
            limit,
        }
    }
}

#[cfg(unix)]
#[test]
fn a_private_directory_cannot_be_selected_by_traversal_or_symlink() {
    use std::os::unix::fs::{MetadataExt, symlink};

    let temp = directory();
    let root = temp.path().canonicalize().unwrap();
    let inside = tempfile::Builder::new()
        .permissions(std::os::unix::fs::PermissionsExt::from_mode(0o700))
        .tempdir_in(&root)
        .unwrap();
    symlink(&root, root.join("alias")).unwrap();
    let private = private_directory(&root).unwrap();
    assert_eq!(
        private.metadata().unwrap().ino(),
        root.metadata().unwrap().ino()
    );
    for rejected in [
        inside.path().join(".."),
        root.join("alias").join(inside.path().file_name().unwrap()),
        root.join("alias"),
        PathBuf::from("/"),
        PathBuf::from("."),
    ] {
        assert!(private_directory(&rejected).is_err(), "{rejected:?}");
    }
}

async fn rejects_oversize(db: Database) {
    let root = directory();
    let files = Files::for_test(root.path(), 1).await;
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

#[cfg(unix)]
#[tokio::test]
async fn replaced_scratch_cannot_import_a_linked_file_into_the_image() {
    let root = directory();
    let files = Files::for_test(root.path(), 1).await;
    let external = tempfile::NamedTempFile::new().unwrap();
    fs::write(external.path(), [1]).unwrap();
    for link in [
        std::os::unix::fs::symlink::<&Path, &Path>,
        fs::hard_link::<&Path, &Path>,
    ] {
        files.start().await.unwrap();
        fs::remove_file(&files.scratch).unwrap();
        link(external.path(), &files.scratch).unwrap();
        assert_eq!(
            files.seal(Uuid::new_v4()).await,
            Err(SnapshotError::ExportFailed)
        );
        files.release().await.unwrap();
        assert_eq!(fs::read(external.path()).unwrap(), [1]);
    }
}

#[cfg(unix)]
#[test]
fn a_renamed_parent_does_not_redirect_creation_or_cleanup() {
    let temp = directory();
    let root = temp.path().canonicalize().unwrap();
    let path = root.join("staging");
    let original = root.join("original");
    fs::create_dir(&path).unwrap();
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
    let handle = private_directory(&path).unwrap();
    fs::rename(&path, &original).unwrap();
    fs::create_dir(&path).unwrap();
    let image = path.join("point.image");
    fs::write(&image, b"unrelated").unwrap();
    create(&handle, &image)
        .unwrap()
        .write_all(b"point")
        .unwrap();
    assert_eq!(fs::read(original.join("point.image")).unwrap(), b"point");
    unlink(&handle, &image).unwrap();
    assert!(!original.join("point.image").exists());
    assert_eq!(fs::read(image).unwrap(), b"unrelated");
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
    let files = Files::for_test(root.path(), 1).await;
    files.start().await.unwrap();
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
    let write_only = Files::for_test(root.path(), 1).await.start().await.unwrap();
    let mut reader = Reader(tokio::fs::File::from_std(write_only));
    assert_eq!(
        reader.read(&mut [0; 1]).await,
        Err(SnapshotError::Unverified)
    );
}
