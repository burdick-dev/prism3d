//! Bound disk across test binaries without a cleanup runtime or a shared database table.

use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use sqlx::PgConnection;

pub(super) struct Database(pub(super) PathBuf);

pub(super) async fn reclaim(directory: &Path, admin: &mut PgConnection) {
    let directory = directory.to_owned();
    let retired = tokio::task::spawn_blocking(move || claim(&directory))
        .await
        .expect("read retired database queue")
        .expect("invalid PRISM3D_TEST_POSTGRES directory");
    if let Some(old) = retired {
        // Never force out a live user.
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "drop database if exists {old}"
        )))
        .execute(admin)
        .await
        .expect("remove retired fixture database");
    }
}

impl Drop for Database {
    fn drop(&mut self) {
        // Drop can run after Tokio shutdown. A missed marker or interrupted claim leaves the
        // database for job teardown, just like the last batch from a successful run.
        let _ = std::fs::File::create_new(&self.0);
    }
}

fn claim(directory: &Path) -> io::Result<Option<String>> {
    for entry in std::fs::read_dir(directory)? {
        let entry = entry?;
        let name = entry.file_name();
        let Some(id) = name.to_str().and_then(|s| s.strip_prefix("test_")) else {
            continue;
        };
        if id.len() != 32 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
            continue;
        }
        // Only the process that atomically unlinked this marker owns the DROP.
        if take(&entry.path())? {
            return Ok(Some(format!("test_{id}")));
        }
    }
    Ok(None)
}

fn take(marker: &Path) -> io::Result<bool> {
    match std::fs::remove_file(marker) {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_one_claimant_can_remove_a_retired_database() {
        let dir = tempfile::tempdir().unwrap();
        let marker = dir.path().join("test_abcdef1234567890abcdef1234567890");
        let owner = Database(marker.clone());
        assert_eq!(claim(dir.path()).unwrap(), None);
        drop(owner);
        assert!(take(&marker).unwrap());
        assert!(!take(&marker).unwrap());
        std::fs::create_dir(&marker).unwrap();
        assert!(matches!(
            claim(dir.path()).unwrap_err().kind(),
            ErrorKind::IsADirectory | ErrorKind::PermissionDenied
        ));
        assert!(marker.is_dir());
    }

    #[test]
    fn arbitrary_names_are_not_database_identifiers_or_cleanup_targets() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["postgres", "test_", "test_abcdef1234567890abcdef123456789;"] {
            let file = dir.path().join(name);
            std::fs::File::create_new(&file).unwrap();
            assert_eq!(claim(dir.path()).unwrap(), None);
            assert!(file.is_file());
        }
    }
}
