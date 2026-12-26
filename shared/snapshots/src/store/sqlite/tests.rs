use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};

use super::*;

#[tokio::test]
async fn sqlite_refuses_a_symlink_substituted_after_scratch_creation() {
    let root = tempfile::Builder::new()
        .permissions(fs::Permissions::from_mode(0o700))
        .tempdir()
        .unwrap();
    let source = root.path().join("owner.db");
    Local::open(&source)
        .unwrap()
        .execute_batch("create table sample (id integer); insert into sample values (7)")
        .unwrap();
    let files = Files::for_test(root.path(), u64::MAX).await;
    let _created = files.start().await.unwrap();
    fs::remove_file(&files.scratch).unwrap();
    let other = tempfile::NamedTempFile::new().unwrap();
    symlink(other.path(), &files.scratch).unwrap();

    let result = backup_database(&source, files.clone(), &["sample"]);
    assert!(
        matches!(
            result,
            Err(Error::Backup(ref error))
                if error.sqlite_error_code() == Some(rusqlite::ErrorCode::CannotOpen)
        ),
        "{result:?}"
    );
    files.release().await.unwrap();
    assert_eq!(fs::read(other.path()).unwrap(), Vec::<u8>::new());
}
