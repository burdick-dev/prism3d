//! Native working copies live in their own namespace, never the blob store.

use std::fs::File;

use axum::http::StatusCode;
#[cfg(any(target_os = "linux", target_os = "macos"))]
use prism3d_storage::registry::Workspace;
use serde::Deserialize;
use uuid::Uuid;

use super::{ApiError, Backend};

pub(in crate::library) const MANIFEST_LIMIT: usize = 4 * 1024 * 1024;
pub(super) const MANIFEST: &str = "project.json";

pub(super) struct WorkingFile {
    pub path: String,
    pub file: File,
    pub size: u64,
    pub sha256: [u8; 32],
}

pub(super) struct ProjectManifest {
    pub path: String,
    pub bytes: Vec<u8>,
    identity: Identity,
}

#[derive(Deserialize, PartialEq)]
struct Identity {
    project_id: Uuid,
    generation: i64,
}

impl Identity {
    fn parse(bytes: &[u8]) -> Option<Self> {
        // Struct deserialization alone would also accept a positional array.
        if bytes.len() > MANIFEST_LIMIT || !bytes.trim_ascii_start().starts_with(b"{") {
            return None;
        }
        serde_json::from_slice(bytes).ok()
    }
}

impl ProjectManifest {
    pub(super) fn valid_receipt(bytes: &[u8]) -> bool {
        Identity::parse(bytes).is_some()
    }

    pub(super) fn can_replace(&self, bytes: &[u8]) -> bool {
        Identity::parse(bytes).is_some_and(|old| {
            old.project_id == self.identity.project_id && old.generation < self.identity.generation
        })
    }
}

pub(in crate::library) fn portable_character(c: char) -> bool {
    c.is_alphanumeric() || " ()[].-_~".contains(c)
}

fn valid_component(name: &str) -> bool {
    !matches!(name, "" | "." | "..")
        && name.len() <= 255
        && name.trim() == name
        && name.chars().all(portable_character)
}

fn valid_slug(slug: &str) -> bool {
    let Some((title, suffix)) = slug.strip_suffix(']').and_then(|s| s.rsplit_once(" [")) else {
        return false;
    };
    valid_component(slug)
        && !title.is_empty()
        && suffix.len() == 12
        && suffix.bytes().all(|c| c.is_ascii_hexdigit())
}

fn valid_working_path(path: &str) -> bool {
    // Split raw strings: Path::components would silently normalize unsafe names.
    let Some((slug, relative)) = path
        .strip_prefix("Projects/")
        .and_then(|s| s.split_once('/'))
    else {
        return false;
    };
    path.len() <= 1024 && valid_slug(slug) && valid_relative_path(relative)
}

pub(super) fn valid_directory(directory: &str) -> bool {
    directory.strip_prefix("Projects/").is_some_and(valid_slug)
}

pub(super) fn valid_relative_path(relative: &str) -> bool {
    let mut components = relative.split('/');
    let first = components.next().unwrap_or_default();
    valid_component(first)
        && !first.eq_ignore_ascii_case(MANIFEST)
        && components.all(valid_component)
}

impl Backend {
    pub(in crate::library) async fn publish_working(
        &self,
        path: &str,
        file: File,
        size: u64,
        sha256: &str,
    ) -> Result<(), ApiError> {
        if !valid_working_path(path) || !super::inventory::hashable(size) {
            return Err(ApiError::storage("validate working file"));
        }
        let mut digest = [0; 32];
        hex::decode_to_slice(sha256, &mut digest)
            .map_err(ApiError::storage_cause("validate working digest"))?;
        let working = WorkingFile {
            path: path.to_owned(),
            file,
            size,
            sha256: digest,
        };
        let accepted = match self {
            Self::S3(bucket) => bucket.publish_working(working).await?,
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            Self::Filesystem(fs) => {
                super::filesystem::publish_working(fs.workspace(), working).await?
            }
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            Self::Managed(bound) => match bound.workspace().await? {
                Workspace::Local(local) => {
                    super::filesystem::publish_working(local, working).await?
                }
                Workspace::Remote(remote) => super::s3::publish_working(&remote, working).await?,
            },
            #[cfg(not(any(target_os = "linux", target_os = "macos")))]
            Self::Managed(_) => return Err(ApiError::storage("open managed working directory")),
        };
        accepted.then_some(()).ok_or(ApiError(
            StatusCode::CONFLICT,
            "A different working file already exists at this path.",
        ))
    }

    pub(in crate::library) async fn publish_manifest(
        &self,
        directory: &str,
        bytes: Vec<u8>,
        project: Uuid,
        generation: i64,
    ) -> Result<(), ApiError> {
        let identity = Identity {
            project_id: project,
            generation,
        };
        if !valid_directory(directory) || Identity::parse(&bytes).as_ref() != Some(&identity) {
            return Err(ApiError::storage("validate project manifest"));
        }
        let manifest = ProjectManifest {
            path: format!("{directory}/{MANIFEST}"),
            bytes,
            identity,
        };
        let accepted = match self {
            Self::S3(bucket) => bucket.publish_manifest(manifest).await?,
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            Self::Filesystem(fs) => {
                super::filesystem::publish_manifest(fs.workspace(), manifest).await?
            }
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            Self::Managed(bound) => match bound.workspace().await? {
                Workspace::Local(local) => {
                    super::filesystem::publish_manifest(local, manifest).await?
                }
                Workspace::Remote(remote) => super::s3::publish_manifest(&remote, manifest).await?,
            },
            #[cfg(not(any(target_os = "linux", target_os = "macos")))]
            Self::Managed(_) => return Err(ApiError::storage("open managed working directory")),
        };
        accepted.then_some(()).ok_or(ApiError(
            StatusCode::CONFLICT,
            "The existing project.json cannot be replaced. Check the project directory.",
        ))
    }
}
