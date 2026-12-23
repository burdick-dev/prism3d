use std::fs::File;
use std::io::Seek;

use axum::body::Body;
use axum::extract::rejection::PathRejection;
use axum::extract::{Path, State};
use axum::http::{HeaderValue, header};
use axum::response::{IntoResponse, Response};
use futures_util::StreamExt;
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use tokio_util::io::ReaderStream;
use uuid::Uuid;

use super::{ApiError, Lease, Library, STORAGE_TIMEOUT, settings, storage, store, with_codec};
use crate::Profile;
use crate::three_mf::{self, Limits, Manifest};

type RevisionPath = Result<Path<(Uuid, Uuid)>, PathRejection>;

pub(super) async fn original(
    State(state): State<Library>,
    profile: Profile,
    path: RevisionPath,
) -> Result<Response, ApiError> {
    serve(state, profile, path, true).await
}

pub(super) async fn revision(
    State(state): State<Library>,
    profile: Profile,
    path: RevisionPath,
) -> Result<Response, ApiError> {
    serve(state, profile, path, false).await
}

async fn serve(
    state: Library,
    profile: Profile,
    path: RevisionPath,
    exact: bool,
) -> Result<Response, ApiError> {
    let Path((id, revision_id)) = path.map_err(|_rejection| ApiError::not_found())?;
    let lease = state.begin_transfer()?;
    let revision = store::revision(&state.pool, profile.0, id, revision_id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    let package = revision.manifest.is_some();
    let (file, length) = match (exact, revision.manifest) {
        (false, Some(manifest)) => {
            store::verify_manifest(Some(&manifest), revision.manifest_sha256.as_deref())?;
            let backend = settings::reader(&state, revision.location_id).await?;
            rebuild(&backend, manifest.0, state.limits, &lease).await?
        }
        _ => {
            let original = revision.original.ok_or_else(ApiError::not_found)?.0;
            let backend = settings::reader(&state, revision.location_id).await?;
            super::original::download(original, &backend, &lease).await?
        }
    };
    Ok(serve_file(
        file,
        length,
        &revision.file_name,
        package,
        lease,
    ))
}

pub(super) fn serve_file(
    file: File,
    length: u64,
    file_name: &str,
    package: bool,
    lease: Lease,
) -> Response {
    let stream = ReaderStream::new(tokio::fs::File::from_std(file)).map(move |chunk| {
        // Include the open temporary file in the transfer limit.
        let _lease = &lease;
        chunk
    });
    // Unknown content is always an attachment. Never render an uploaded
    // document as HTML or execute scripts under the workshop origin.
    let mime = if package {
        "model/3mf"
    } else {
        "application/octet-stream"
    };
    (
        [
            (header::CONTENT_TYPE, HeaderValue::from_static(mime)),
            (header::CONTENT_LENGTH, HeaderValue::from(length)),
            (header::CONTENT_DISPOSITION, attachment(file_name, package)),
            (
                header::X_CONTENT_TYPE_OPTIONS,
                HeaderValue::from_static("nosniff"),
            ),
        ],
        Body::from_stream(stream),
    )
        .into_response()
}

pub(super) async fn rebuild(
    backend: &storage::Backend,
    manifest: Manifest,
    limits: Limits,
    lease: &Lease,
) -> Result<(File, u64), ApiError> {
    let directory = tokio::time::timeout(STORAGE_TIMEOUT, backend.fetch(&manifest, limits))
        .await
        .map_err(|_elapsed| ApiError::storage("time out reading package"))??;
    with_codec(lease.clone(), move || {
        let output = tempfile::tempfile().map_err(ApiError::local_cause("create rebuilt spool"))?;
        let mut file = three_mf::rebuild(&manifest, output, |key| {
            storage::open_fetched(&directory, key)
        })
        .map_err(ApiError::storage_cause("verify and rebuild package"))?;
        let length = file
            .stream_position()
            .map_err(ApiError::local_cause("size rebuilt spool"))?;
        file.rewind()
            .map_err(ApiError::local_cause("rewind rebuilt spool"))?;
        Ok((file, length))
    })
    .await
}

fn attachment(file_name: &str, package: bool) -> HeaderValue {
    const ESCAPE: &AsciiSet = &NON_ALPHANUMERIC.remove(b'-').remove(b'_').remove(b'.');
    let fallback = if package {
        "project.3mf"
    } else {
        "project.bin"
    };
    let encoded = utf8_percent_encode(file_name, ESCAPE);
    let value = format!("attachment; filename=\"{fallback}\"; filename*=UTF-8''{encoded}");
    HeaderValue::from_str(&value).expect("attachment uses only safe ASCII")
}
