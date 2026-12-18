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
        let root = root.to_owned();
        platform::bounded(8, move || platform::scan(&root, maximum)).await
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
        platform::bounded(30, move || {
            let mut file =
                tempfile::tempfile().map_err(|_| ApiError::local("create Inbox copy"))?;
            platform::copy(&root, &name, &version, maximum, &mut file)?;
            file.rewind()
                .map_err(|_| ApiError::local("rewind Inbox copy"))?;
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

    use super::{ApiError, Entry, Listing, Path, unavailable};
    use crate::library::storage::{read_only, with_worker};
    use crate::library::upload::valid_file_name;

    const SCAN_LIMIT: usize = 1024;
    const RESULT_LIMIT: usize = 100;
    const SETTLE: Duration = Duration::from_secs(2);

    pub(super) async fn bounded<T: Send + 'static>(
        seconds: u64,
        job: impl FnOnce() -> Result<T, ApiError> + Send + 'static,
    ) -> Result<T, ApiError> {
        static WORKERS: Semaphore = Semaphore::const_new(4);
        tokio::time::timeout(Duration::from_secs(seconds), async {
            let permit = WORKERS.acquire().await.map_err(|_| unavailable())?;
            with_worker(permit, "read Inbox", job).await?
        })
        .await
        .map_err(|_| unavailable())?
    }

    struct Root {
        dir: File,
        identity: Sha256,
    }

    impl Root {
        fn open(path: &Path) -> Result<Self, ApiError> {
            let dir = read_only::directory(path).map_err(|_| unavailable())?;
            // Even a dangling symlink or a damaged marker excludes a managed root.
            if !matches!(
                fs::statat(&dir, read_only::MARKER, AtFlags::SYMLINK_NOFOLLOW),
                Err(rustix::io::Errno::NOENT)
            ) {
                return Err(unavailable());
            }
            let metadata = dir.metadata().map_err(|_| unavailable())?;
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

        fn candidate(&self, name: &str, maximum: u64) -> Option<(File, Entry)> {
            let file = self.open_model(name)?;
            let metadata = file.metadata().ok()?;
            // Clock skew on a share shouldn't hide a completed download. The
            // version checks still reject a file that changes during import.
            let age = metadata.modified().ok()?.elapsed().unwrap_or(SETTLE);
            if age < SETTLE || !(1..=maximum).contains(&metadata.len()) {
                return None;
            }
            let entry = Entry {
                name: name.to_owned(),
                size: metadata.len(),
                version: self.version(name, &metadata),
                modified_at: metadata.mtime(),
            };
            Some((file, entry))
        }

        fn listed_entry(&self, name: &CStr, maximum: u64) -> Option<Entry> {
            let (_, entry) = self.candidate(name.to_str().ok()?, maximum)?;
            Some(entry)
        }

        fn selection(
            &self,
            name: &str,
            version: &str,
            maximum: u64,
        ) -> Result<(File, Entry), ApiError> {
            self.candidate(name, maximum)
                .filter(|(_, entry)| entry.version == version)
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

    pub(super) fn scan(path: &Path, maximum: u64) -> Result<Listing, ApiError> {
        let root = Root::open(path)?;
        let mut files = Vec::new();
        let mut scanned = 0;
        let mut truncated = false;
        for child in Dir::read_from(&root.dir).map_err(|_| unavailable())? {
            let child = child.map_err(|_| unavailable())?;
            if matches!(child.file_name().to_bytes(), b"." | b"..") {
                continue;
            }
            if scanned == SCAN_LIMIT {
                truncated = true;
                break;
            }
            scanned += 1;
            files.extend(root.listed_entry(child.file_name(), maximum));
        }
        files.sort_unstable_by(|a, b| b.modified_at.cmp(&a.modified_at).then(a.name.cmp(&b.name)));
        truncated |= files.len() > RESULT_LIMIT;
        files.truncate(RESULT_LIMIT);
        Ok(Listing { files, truncated })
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
        let mut bounded = (&mut file).take(entry.size + 1);
        let copied = io::copy(&mut bounded, &mut output).map_err(|_| unavailable())?;
        let after = file.metadata().map_err(|_| stale())?;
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
