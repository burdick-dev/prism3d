//! Read-only access to one configured Inbox. Never resolve a client-supplied path.

use std::fs::File;
use std::path::Path;

use axum::http::StatusCode;
use serde::Serialize;

use crate::library::ApiError;

#[derive(Serialize)]
pub(in crate::library) struct Listing {
    pub(in crate::library) files: Vec<Entry>,
    pub(in crate::library) truncated: bool,
}

#[derive(Serialize)]
pub(in crate::library) struct Entry {
    pub(in crate::library) name: String,
    pub(in crate::library) size: u64,
    pub(in crate::library) version: String,
    pub(in crate::library) modified_at: i64,
}

fn unavailable() -> ApiError {
    ApiError(
        StatusCode::SERVICE_UNAVAILABLE,
        "The Inbox is unavailable. Try again later.",
    )
}

pub(super) async fn list(root: &Path, maximum: u64) -> Result<Listing, ApiError> {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        platform::list(root, maximum).await
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        let _ = (root, maximum);
        Err(unavailable())
    }
}

pub(super) async fn snapshot(
    root: &Path,
    name: &str,
    version: &str,
    maximum: u64,
) -> Result<File, ApiError> {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        use std::io::Seek;

        if !platform::eligible_name(name) || version.len() != 64 {
            return Err(platform::stale());
        }
        let (root, name, version) = (root.to_owned(), name.to_owned(), version.to_owned());
        platform::bounded(platform::deadline(30), move || {
            let mut file =
                tempfile::tempfile().map_err(ApiError::local_cause("create Inbox copy"))?;
            platform::copy(&root, &name, &version, maximum, &mut file)?;
            file.rewind()
                .map_err(ApiError::local_cause("rewind Inbox copy"))?;
            Ok(file)
        })
        .await
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        let _ = (root, name, version, maximum);
        Err(unavailable())
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
mod platform {
    use std::ffi::CStr;
    use std::fs::{File, Metadata};
    use std::io::{self, Read, Write};
    use std::os::unix::fs::MetadataExt;
    use std::time::Duration;

    use rustix::fs::{self, AtFlags, Dir, FileType};
    use sha2::{Digest, Sha256};
    use tokio::sync::Semaphore;
    use tokio::time::Instant;

    use super::{ApiError, Entry, Listing, Path, unavailable};
    use crate::library::storage::read_only;
    use crate::library::upload::valid_file_name;
    use crate::library::worker;

    const SCAN_LIMIT: usize = 1024;
    const RESULT_LIMIT: usize = 100;
    const SETTLE: Duration = Duration::from_secs(2);

    pub(super) fn deadline(seconds: u64) -> Instant {
        Instant::now() + Duration::from_secs(seconds)
    }

    /// An Inbox read or copy failed. The cause goes to the log and the answer stays the same.
    fn unreadable(cause: impl std::fmt::Display) -> ApiError {
        tracing::warn!(%cause, "Projects Inbox unavailable");
        unavailable()
    }

    pub(super) async fn bounded<T: Send + 'static>(
        deadline: Instant,
        job: impl FnOnce() -> Result<T, ApiError> + Send + 'static,
    ) -> Result<T, ApiError> {
        static WORKERS: Semaphore = Semaphore::const_new(4);
        tokio::time::timeout_at(deadline, async {
            let permit = WORKERS.acquire().await.map_err(|_closed| unavailable())?;
            worker::run(permit, "read Inbox", job).await?
        })
        .await
        .map_err(|_elapsed| unavailable())?
    }

    struct Root {
        dir: File,
        identity: Sha256,
    }

    impl Root {
        fn open(path: &Path) -> Result<Self, ApiError> {
            let dir = read_only::directory(path).map_err(unreadable)?;
            // Even a dangling symlink or a damaged marker excludes a managed root.
            if !matches!(
                fs::statat(&dir, read_only::MARKER, AtFlags::SYMLINK_NOFOLLOW),
                Err(rustix::io::Errno::NOENT)
            ) {
                return Err(unavailable());
            }
            let metadata = dir.metadata().map_err(unreadable)?;
            let identity = Sha256::new()
                .chain_update(path.as_os_str().as_encoded_bytes())
                .chain_update([0])
                .chain_update(metadata.dev().to_le_bytes())
                .chain_update(metadata.ino().to_le_bytes());
            Ok(Self { dir, identity })
        }

        fn open_model(&self, name: &str) -> Option<File> {
            if !eligible_name(name) {
                return None;
            }
            // Don't open known devices. The descriptor checks still apply if
            // the directory entry is swapped between statat and openat.
            let stat = fs::statat(&self.dir, name, AtFlags::SYMLINK_NOFOLLOW).ok()?;
            if FileType::from_raw_mode(stat.st_mode) != FileType::RegularFile {
                return None;
            }
            read_only::regular_file(&self.dir, name.as_ref()).ok()
        }

        fn candidate(&self, name: &str, maximum: u64) -> Option<Candidate> {
            let file = self.open_model(name)?;
            let metadata = file.metadata().ok()?;
            if !(1..=maximum).contains(&metadata.len()) {
                return None;
            }
            let future = match metadata.modified().ok()?.elapsed() {
                Ok(age) if age < SETTLE => return None,
                Ok(_) => false,
                Err(_) => true,
            };
            let entry = Entry {
                name: name.to_owned(),
                size: metadata.len(),
                version: self.version(name, &metadata),
                modified_at: metadata.mtime(),
            };
            Some(Candidate {
                file,
                entry,
                future,
            })
        }

        fn selection(
            &self,
            name: &str,
            version: &str,
            maximum: u64,
        ) -> Result<(File, Entry), ApiError> {
            self.candidate(name, maximum)
                .filter(|candidate| candidate.entry.version == version)
                .map(|candidate| (candidate.file, candidate.entry))
                .ok_or_else(stale)
        }

        fn version(&self, name: &str, file: &Metadata) -> String {
            // Exclude atime: reading the snapshot can update it.
            let digest = self
                .identity
                .clone()
                .chain_update(name)
                .chain_update(file.dev().to_le_bytes())
                .chain_update(file.ino().to_le_bytes())
                .chain_update(file.len().to_le_bytes())
                .chain_update(file.mtime().to_le_bytes())
                .chain_update(file.mtime_nsec().to_le_bytes())
                .chain_update(file.ctime().to_le_bytes())
                .chain_update(file.ctime_nsec().to_le_bytes())
                .finalize();
            hex::encode(digest)
        }
    }

    pub(super) fn eligible_name(name: &str) -> bool {
        if name.starts_with('.') || !valid_file_name(name) {
            return false;
        }
        let lower = name.to_ascii_lowercase();
        ![
            ".part.3mf",
            ".partial.3mf",
            ".crdownload.3mf",
            ".download.3mf",
            ".tmp.3mf",
        ]
        .iter()
        .any(|suffix| lower.ends_with(suffix))
    }

    struct Candidate {
        file: File,
        entry: Entry,
        future: bool,
    }

    #[derive(Default)]
    pub(super) struct Scan {
        ready: Vec<Entry>,
        pending: Vec<Entry>,
        truncated: bool,
    }

    pub(super) async fn list(path: &Path, maximum: u64) -> Result<Listing, ApiError> {
        let limit = deadline(8);
        let root = path.to_owned();
        let scan = bounded(limit, move || scan(&root, maximum)).await?;
        if scan.pending.is_empty() {
            return Ok(scan.listing());
        }
        // A share's clock may run ahead. Observe all such files together,
        // without holding a filesystem worker or any open files while waiting.
        tokio::time::timeout_at(limit, tokio::time::sleep(SETTLE))
            .await
            .map_err(|_elapsed| unavailable())?;
        let root = path.to_owned();
        bounded(limit, move || scan.recheck(&root, maximum)).await
    }

    pub(super) fn scan(path: &Path, maximum: u64) -> Result<Scan, ApiError> {
        let root = Root::open(path)?;
        let mut scan = Scan::default();
        let mut scanned = 0;
        for child in Dir::read_from(&root.dir).map_err(unreadable)? {
            let child = child.map_err(unreadable)?;
            if matches!(child.file_name().to_bytes(), b"." | b"..") {
                continue;
            }
            if scanned == SCAN_LIMIT {
                scan.truncated = true;
                break;
            }
            scanned += 1;
            scan.consider(&root, child.file_name(), maximum);
        }
        Ok(scan)
    }

    impl Scan {
        fn consider(&mut self, root: &Root, name: &CStr, maximum: u64) {
            let Ok(name) = name.to_str() else {
                return;
            };
            let Some(candidate) = root.candidate(name, maximum) else {
                return;
            };
            if candidate.future {
                self.pending.push(candidate.entry);
            } else {
                self.ready.push(candidate.entry);
            }
        }

        pub(super) fn recheck(mut self, path: &Path, maximum: u64) -> Result<Listing, ApiError> {
            let root = Root::open(path)?;
            self.ready.extend(
                self.pending
                    .drain(..)
                    .filter(|entry| root.selection(&entry.name, &entry.version, maximum).is_ok()),
            );
            Ok(self.listing())
        }

        pub(super) fn listing(self) -> Listing {
            let mut files = self.ready;
            files.sort_unstable_by(|a, b| {
                b.modified_at.cmp(&a.modified_at).then(a.name.cmp(&b.name))
            });
            let truncated = self.truncated || files.len() > RESULT_LIMIT;
            files.truncate(RESULT_LIMIT);
            Listing { files, truncated }
        }
    }

    pub(super) fn stale() -> ApiError {
        ApiError::invalid("Refresh the Inbox and choose the file again.")
    }

    pub(super) fn copy(
        path: &Path,
        name: &str,
        version: &str,
        maximum: u64,
        mut output: impl Write,
    ) -> Result<(), ApiError> {
        let root = Root::open(path)?;
        let (mut file, entry) = root.selection(name, version, maximum)?;
        let mut bounded = worker::Reader(&mut file).take(entry.size + 1);
        let copied = io::copy(&mut bounded, &mut output).map_err(unreadable)?;
        let after = file.metadata().map_err(|_metadata_error| stale())?;
        if copied != entry.size || root.version(name, &after) != version {
            return Err(stale());
        }
        // The handle can still be valid after the directory or filename was
        // replaced. Rewalk from / while the original descriptors remain open.
        Root::open(path)?.selection(name, version, maximum)?;
        Ok(())
    }
}

#[cfg(all(test, any(target_os = "linux", target_os = "macos")))]
mod tests;
