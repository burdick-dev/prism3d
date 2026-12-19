//! Only a complete, verified archive may become a response. Never open a
//! working copy or use a path from the snapshot to locate bytes.
mod archive;

use std::collections::HashMap;
use std::fs::File;

use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use futures_util::StreamExt;
use serde_json::Value;
use tokio_util::io::ReaderStream;
use uuid::Uuid;

use super::{Detail, Entry};
use crate::Profile;
use crate::library::{
    ApiError, Lease, Library, STORAGE_TIMEOUT, SupportFolders, download as revisions, original,
    rights, settings, storage::Backend, store, upload, with_codec, working::paths::Paths,
};

const MAX_ENTRIES: usize = 1000;
const MAX_BYTES: u64 = 512 * 1024 * 1024;

pub(super) async fn download(
    State(state): State<Library>,
    profile: Profile,
    path: super::SnapshotPath,
) -> Result<Response, ApiError> {
    let Path((project, snapshot)) = path.map_err(|_| ApiError::not_found())?;
    let lease = state.begin_transfer()?;
    let mut detail = super::detail(&state.pool, profile.0, project, snapshot).await?;
    detail.access.require_export()?;
    // Export credit, never an apparent transfer of the importer's grants.
    for entry in detail.files.iter_mut().chain(&mut detail.dependencies) {
        entry.permissions = None;
    }
    let build = build(&state, profile.0, &detail, &lease);
    let (file, length) = tokio::time::timeout(STORAGE_TIMEOUT, build)
        .await
        .map_err(|_| ApiError::storage("time out exporting snapshot"))??;
    let stream = ReaderStream::new(tokio::fs::File::from_std(file)).map(move |chunk| {
        let _lease = &lease;
        chunk
    });
    let name = format!(
        "attachment; filename=\"snapshot-{}.zip\"",
        detail.summary.id
    );
    Ok((
        [
            (
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/zip"),
            ),
            (header::CONTENT_LENGTH, HeaderValue::from(length)),
            (
                header::CONTENT_DISPOSITION,
                HeaderValue::from_str(&name).expect("ASCII UUID"),
            ),
            (
                header::X_CONTENT_TYPE_OPTIONS,
                HeaderValue::from_static("nosniff"),
            ),
        ],
        Body::from_stream(stream),
    )
        .into_response())
}

fn too_large() -> ApiError {
    ApiError(
        StatusCode::PAYLOAD_TOO_LARGE,
        "A snapshot download is limited to 1000 files and 512 MiB.",
    )
}

// Reject known oversize exports before fetching anything. The spool also
// caps rebuilt packages, project.json and ZIP headers as they are written.
fn preflight(sizes: impl Iterator<Item = Option<i64>>) -> Result<(), ApiError> {
    let mut left = MAX_BYTES;
    for (index, size) in sizes.enumerate() {
        let size = size.unwrap_or(0) as u64;
        if index >= MAX_ENTRIES || size >= left {
            return Err(too_large());
        }
        left -= size;
    }
    Ok(())
}

fn moved() -> ApiError {
    ApiError(
        StatusCode::CONFLICT,
        "The project moved. Retry the download.",
    )
}

async fn binding(state: &Library, profile: Uuid, project: Uuid) -> Result<(Uuid, Uuid), ApiError> {
    let current = store::get(&state.pool, profile, project)
        .await?
        .ok_or_else(ApiError::not_found)?;
    Ok((current.location_id, current.location_revision))
}

async fn build(
    state: &Library,
    profile: Uuid,
    detail: &Detail,
    lease: &Lease,
) -> Result<(File, u64), ApiError> {
    let entries = detail.files.iter().chain(&detail.dependencies);
    preflight(entries.map(|entry| entry.size))?;
    let project = detail.project_id;
    let location = binding(state, profile, project).await?;
    let source = Source {
        state,
        profile,
        project,
        location: location.0,
        backend: settings::reader(state, location.0).await?,
        lease,
    };
    let mut manifest =
        serde_json::to_value(detail).map_err(|_| ApiError::internal("encode snapshot manifest"))?;
    if let Some(fields) = manifest.as_object_mut() {
        fields.remove("zip_export");
        fields.remove("restore");
    }
    let mut layout = Layout::new(detail);
    let mut zip = with_codec(lease.clone(), archive::Archive::new).await?;
    for (section, entries) in [
        ("files", &detail.files),
        ("dependencies", &detail.dependencies),
    ] {
        for (i, entry) in entries.iter().enumerate() {
            let (file, size) = source.fetch(entry).await?;
            let path = layout.path(entry, section == "dependencies", i + 1);
            let (next, written) =
                with_codec(lease.clone(), move || zip.add(path, file, size)).await?;
            zip = next;
            if entry
                .sha256
                .as_ref()
                .is_some_and(|hash| hash != &written.sha256)
            {
                return Err(ApiError::local("verify snapshot spool digest"));
            }
            let record = &mut manifest[section][i];
            record["path"] = Value::String(written.path);
            record["size"] = size.into();
            record["sha256"] = Value::String(written.sha256);
            record["rebuilt"] = entry.size.is_none().into();
        }
    }
    let result = with_codec(lease.clone(), move || zip.finish(manifest)).await?;
    // Check membership and the binding revision after the last read. A move
    // away and back invalidates the spool even when the location ID matches.
    if binding(state, profile, project).await? != location {
        return Err(moved());
    }
    let mut db = state.pool.acquire().await?;
    rights::snapshot(&mut db, project, profile, detail.summary.id)
        .await?
        .require_export()?;
    Ok(result)
}

struct Source<'a> {
    state: &'a Library,
    profile: Uuid,
    project: Uuid,
    location: Uuid,
    backend: Backend,
    lease: &'a Lease,
}

impl Source<'_> {
    async fn fetch(&self, entry: &Entry) -> Result<(File, u64), ApiError> {
        let revision = store::revision(
            &self.state.pool,
            self.profile,
            self.project,
            entry.revision_id,
        )
        .await?
        .ok_or_else(ApiError::not_found)?;
        if revision.location_id != self.location {
            return Err(moved());
        }
        let limits = self.state.limits;
        match (revision.original, entry.size, &entry.sha256) {
            (Some(original), Some(size), Some(hash))
                if original.size == size as u64 && original.sha256.to_string() == *hash =>
            {
                original::download(original.0, &self.backend, limits, self.lease).await
            }
            (None, None, None) if upload::has_3mf_extension(&entry.file_name) => {
                let package = revision
                    .manifest
                    .ok_or_else(|| ApiError::storage("find legacy package"))?;
                store::verify_manifest(Some(&package), revision.manifest_sha256.as_deref())?;
                revisions::rebuild(&self.backend, package.0, limits, self.lease).await
            }
            _ => Err(ApiError::storage("match snapshot original")),
        }
    }
}

struct Layout {
    paths: Paths,
    models: HashMap<Uuid, String>,
    folders: SupportFolders,
}

impl Layout {
    fn new(detail: &Detail) -> Self {
        // Different ASCII prefixes also prevent an unassigned file in Models/
        // from aliasing a model directory on a case-folding filesystem.
        let mut paths = Paths::default();
        let mut models = HashMap::new();
        for (i, model) in detail.models.iter().enumerate() {
            let label = format!("M{:04} {:.24}", i + 1, model.name);
            models.insert(model.id, paths.model(&label));
        }
        Self {
            paths,
            models,
            folders: SupportFolders::default(),
        }
    }

    fn path(&mut self, entry: &Entry, dependency: bool, number: usize) -> String {
        let model = entry.model_id.and_then(|id| self.models.get(&id));
        let folder = if dependency {
            "Dependencies"
        } else {
            self.folders.folder(&entry.kind, model.map(String::as_str))
        };
        // Ordinals keep even Unicode aliases and Windows device names distinct.
        let name = format!("{number:04} {}", entry.file_name);
        self.paths
            .file(folder, &name, entry.revision_number, entry.revision_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::iter::repeat_n;

    #[test]
    fn preflight_counts_legacy_files_and_accumulates_original_sizes() {
        assert!(preflight(repeat_n(None, 1000)).is_ok());
        assert!(preflight(repeat_n(None, 1001)).is_err());
        let full_file = Some(64 * 1024 * 1024);
        assert!(preflight(repeat_n(full_file, 7)).is_ok());
        // Even an empty project.json and the ZIP headers need room.
        assert!(preflight(repeat_n(full_file, 8)).is_err());
        assert!(preflight(repeat_n(full_file, 9)).is_err());
    }
}
