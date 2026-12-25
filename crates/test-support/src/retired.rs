//! Bound disk across test binaries without a cleanup runtime or a shared database table.

use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use sqlx::PgConnection;

pub(super) struct Database(PathBuf);

#[derive(Clone)]
pub(super) struct Queue(PathBuf);

impl Queue {
    pub(super) fn new(password: &str, port: u16) -> Self {
        let leaf = format!("{}-{port}", super::cluster(password));
        Self(std::env::temp_dir().join(leaf))
    }

    pub(super) async fn verify(&self) {
        let queue = self.clone();
        let metadata = tokio::task::spawn_blocking(move || queue.0.symlink_metadata())
            .await
            .expect("check job queue")
            .expect("missing or stale PRISM3D_TEST_POSTGRES");
        assert!(
            metadata.is_dir(),
            "expected a private job directory, not a link"
        );
    }

    pub(super) fn retire_on_drop(&self, name: &str) -> Database {
        Database(self.0.join(name))
    }

    pub(super) async fn reclaim(&self, admin: &mut PgConnection) {
        // A fixture can drop before the last worker, listener or cloned pool does. Skip
        // busy markers rather than queueing behind PostgreSQL's DROP DATABASE timeout.
        let busy: Vec<String> = sqlx::query_scalar(
            "select distinct datname::text from pg_stat_activity where datname is not null",
        )
        .fetch_all(&mut *admin)
        .await
        .expect("list databases with live sessions");
        let queue = self.clone();
        let retired = tokio::task::spawn_blocking(move || queue.claim(&busy))
            .await
            .expect("read retired database queue")
            .expect("invalid PRISM3D_TEST_POSTGRES directory");
        if let Some(old) = retired {
            let start = std::time::Instant::now();
            let result = sqlx::query(sqlx::AssertSqlSafe(format!(
                "drop database if exists {old}"
            )))
            .execute(admin)
            .await;
            crate::elapsed("drop", start);
            if let Err(sqlx::Error::Database(error)) = &result
                && self.requeue_if_busy(&old, error.code().as_deref())
            {
                return;
            }
            result.expect("remove retired fixture database");
        }
    }

    // A session can arrive after the snapshot. Only object_in_use is deferrable.
    fn requeue_if_busy(&self, name: &str, sqlstate: Option<&str>) -> bool {
        if sqlstate != Some("55006") {
            return false;
        }
        drop(self.retire_on_drop(name));
        true
    }

    fn claim(&self, busy: &[String]) -> io::Result<Option<String>> {
        for entry in self.0.read_dir()? {
            let entry = entry?;
            let name = entry.file_name();
            let Some(id) = name.to_str().and_then(|s| s.strip_prefix("test_")) else {
                continue;
            };
            if id.len() != 32 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
                continue;
            }
            // Only the process that atomically unlinked this marker owns the DROP.
            let database = format!("test_{id}");
            if !busy.contains(&database) && take(&entry.path())? {
                return Ok(Some(database));
            }
        }
        Ok(None)
    }
}

impl Drop for Database {
    fn drop(&mut self) {
        // Drop can run after Tokio shutdown. A missed marker or interrupted claim leaves the
        // database for job teardown, just like the last batch from a successful run.
        let _ = std::fs::File::create_new(&self.0);
    }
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
    fn a_racing_connection_returns_the_claim_but_insufficient_privilege_is_fatal() {
        let dir = tempfile::tempdir().unwrap();
        let queue = Queue(dir.path().to_owned());
        let name = "test_0123456789abcdef0123456789abcdef";
        assert!(!queue.requeue_if_busy(name, Some("42501")));
        assert!(!queue.requeue_if_busy(name, None));
        assert_eq!(queue.claim(&[]).unwrap(), None);
        assert!(queue.requeue_if_busy(name, Some("55006")));
        assert_eq!(queue.claim(&[name.to_owned()]).unwrap(), None);
        assert_eq!(queue.claim(&[]).unwrap().as_deref(), Some(name));
    }

    #[test]
    fn only_one_claimant_can_remove_a_retired_database() {
        let dir = tempfile::tempdir().unwrap();
        let queue = Queue(dir.path().to_owned());
        let marker = dir.path().join("test_abcdef1234567890abcdef1234567890");
        let owner = Database(marker.clone());
        assert_eq!(queue.claim(&[]).unwrap(), None);
        drop(owner);
        assert!(take(&marker).unwrap());
        assert!(!take(&marker).unwrap());
        std::fs::create_dir(&marker).unwrap();
        assert!(matches!(
            queue.claim(&[]).unwrap_err().kind(),
            ErrorKind::IsADirectory | ErrorKind::PermissionDenied
        ));
        assert!(marker.is_dir());
    }

    #[test]
    fn arbitrary_names_are_not_database_identifiers_or_cleanup_targets() {
        let dir = tempfile::tempdir().unwrap();
        let queue = Queue(dir.path().to_owned());
        for name in ["postgres", "test_", "test_abcdef1234567890abcdef123456789;"] {
            let file = dir.path().join(name);
            std::fs::File::create_new(&file).unwrap();
            assert_eq!(queue.claim(&[]).unwrap(), None);
            assert!(file.is_file());
        }
    }
}
