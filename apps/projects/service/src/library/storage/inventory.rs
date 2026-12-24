//! Only compare a complete listing against the database. The storage copy of
//! project.json is a byte-for-byte guard, never a source of paths.

use std::time::SystemTime;

use axum::http::StatusCode;
#[cfg(any(target_os = "linux", target_os = "macos"))]
use prism3d_storage::registry::Workspace;

use super::publication::{MANIFEST, ProjectManifest, valid_directory, valid_relative_path};
use super::{ApiError, Backend};

pub(super) const ENTRIES: usize = 1000;
const DEPTH: usize = 8;

#[derive(Debug)]
pub(in crate::library) struct Observed {
    /// Directories end in `/` so a file replaced by an empty directory isn't
    /// missing, but a normal parent directory doesn't mask missing children.
    pub path: String,
    pub size: u64,
    pub sha256: Option<String>,
    /// A recent digest can rule out a change, but cannot authorize an import.
    pub quiet_seconds: u64,
}

impl Observed {
    pub(super) fn pending(path: String, size: u64) -> Self {
        Self {
            path,
            size,
            sha256: None,
            quiet_seconds: 0,
        }
    }

    pub(in crate::library) fn settled(&self) -> bool {
        self.quiet_seconds >= SETTLE_SECONDS
    }
}

pub(super) fn hashable(size: u64) -> bool {
    size > 0 && i64::try_from(size).is_ok()
}

pub(super) const SETTLE_SECONDS: u64 = 2;

pub(super) fn quiet_seconds(modified: SystemTime) -> u64 {
    modified.elapsed().unwrap_or_default().as_secs()
}

pub(super) fn changed() -> ApiError {
    ApiError(
        StatusCode::CONFLICT,
        "The working directory changed or cannot be checked safely. Check the files and scan again.",
    )
}

fn ignored_name(name: &str) -> bool {
    if hidden_or_backup(name) {
        return true;
    }
    let lower = name.to_ascii_lowercase();
    lower.split('.').skip(1).any(temporary_extension) || sensitive_name(&lower)
}

fn hidden_or_backup(name: &str) -> bool {
    // Dot components must reach path validation, not disappear as hidden files.
    !matches!(name, "." | "..") && (name.starts_with(['.', '~', '#']) || name.ends_with('~'))
}

fn temporary_extension(part: &str) -> bool {
    matches!(
        part,
        "part"
            | "partial"
            | "crdownload"
            | "download"
            | "tmp"
            | "temp"
            | "lock"
            | "lck"
            | "swp"
            | "swo"
            | "bak"
            | "backup"
            | "autosave"
            | "fcbak"
    ) || part
        .strip_prefix("fcstd")
        .is_some_and(|s| s.parse::<u32>().is_ok())
}

fn sensitive_name(name: &str) -> bool {
    const PRIVATE: &[&str] = &[
        "credential",
        "password",
        "passwd",
        "secret",
        "access-key",
        "access_key",
        "id_rsa",
        "id_dsa",
        "id_ed25519",
        "id_ecdsa",
    ];
    PRIVATE.iter().any(|word| name.contains(word))
        || name.split('.').any(|ext| {
            matches!(
                ext,
                "key" | "pem" | "p12" | "pfx" | "ppk" | "env" | "token" | "kdbx"
            )
        })
}

pub(super) fn ignored(path: &str) -> bool {
    path.eq_ignore_ascii_case(MANIFEST) || path.split('/').any(ignored_name)
}

/// Apply to previously published paths too: ignoring a file isn't a deletion.
pub(in crate::library) fn eligible_working_path(path: &str) -> bool {
    valid_relative_path(path) && path.split('/').count() <= DEPTH && !ignored(path)
}

pub(super) fn eligible(directory: &str, path: &str) -> bool {
    directory.len() + 1 + path.len() <= 1024 && eligible_working_path(path)
}

fn check_receipt(directory: &str, expected: &[u8]) -> Result<(), ApiError> {
    if !valid_directory(directory) || !ProjectManifest::valid_receipt(expected) {
        return Err(changed());
    }
    Ok(())
}

impl Backend {
    /// Verify a possible publication receipt without ever creating or replacing it.
    pub(in crate::library) async fn verify_manifest(
        &self,
        directory: &str,
        expected: &[u8],
    ) -> Result<(), ApiError> {
        check_receipt(directory, expected)?;
        match self {
            Self::S3(bucket) => bucket
                .matches_manifest(&format!("{directory}/{MANIFEST}"), expected)
                .await?
                .then_some(())
                .ok_or_else(changed),
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            Self::Filesystem(fs) => {
                super::filesystem::verify_manifest(fs.workspace(), directory, expected).await
            }
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            Self::Managed(bound) => match bound.workspace().await? {
                Workspace::Local(local) => {
                    super::filesystem::verify_manifest(local, directory, expected).await
                }
                Workspace::Remote(remote) => {
                    super::s3::verify_manifest(&remote, directory, expected).await
                }
            },
            #[cfg(not(any(target_os = "linux", target_os = "macos")))]
            Self::Managed(_) => Err(ApiError::storage("open managed working directory")),
        }
    }

    pub(in crate::library) async fn scan_working(
        &self,
        directory: &str,
        expected_manifest: &[u8],
    ) -> Result<Vec<Observed>, ApiError> {
        check_receipt(directory, expected_manifest)?;
        match self {
            Self::S3(bucket) => bucket.scan_working(directory, expected_manifest).await,
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            Self::Filesystem(fs) => {
                super::filesystem::scan_working(fs.workspace(), directory, expected_manifest).await
            }
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            Self::Managed(bound) => match bound.workspace().await? {
                Workspace::Local(local) => {
                    super::filesystem::scan_working(local, directory, expected_manifest).await
                }
                Workspace::Remote(remote) => {
                    super::s3::scan_working(&remote, directory, expected_manifest).await
                }
            },
            #[cfg(not(any(target_os = "linux", target_os = "macos")))]
            Self::Managed(_) => Err(ApiError::storage("open managed working directory")),
        }
    }

    pub(in crate::library) async fn snapshot_working(
        &self,
        directory: &str,
        path: &str,
        sha256: &str,
        expected_manifest: &[u8],
        quiet: u64,
    ) -> Result<std::fs::File, ApiError> {
        check_receipt(directory, expected_manifest)?;
        if !eligible(directory, path) || sha256.len() != 64 {
            return Err(changed());
        }
        let minimum = quiet.max(SETTLE_SECONDS);
        match self {
            Self::S3(bucket) => {
                bucket
                    .snapshot_working(directory, path, sha256, expected_manifest, minimum)
                    .await
            }
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            Self::Filesystem(fs) => {
                super::filesystem::snapshot_working(
                    fs.workspace(),
                    directory,
                    path,
                    sha256,
                    expected_manifest,
                    minimum,
                )
                .await
            }
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            Self::Managed(bound) => match bound.workspace().await? {
                Workspace::Local(local) => {
                    super::filesystem::snapshot_working(
                        local,
                        directory,
                        path,
                        sha256,
                        expected_manifest,
                        minimum,
                    )
                    .await
                }
                Workspace::Remote(remote) => {
                    super::s3::snapshot_working(
                        &remote,
                        directory,
                        path,
                        sha256,
                        expected_manifest,
                        minimum,
                    )
                    .await
                }
            },
            #[cfg(not(any(target_os = "linux", target_os = "macos")))]
            Self::Managed(_) => Err(ApiError::storage("open managed working directory")),
        }
    }
}
