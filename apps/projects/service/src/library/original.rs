//! Every upload retains its exact bytes. Only a 3MF also has a part manifest.
//! Never reconstruct an original from parts or reopen the Inbox path.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, BufRead, BufReader, BufWriter, Seek, Write};
use std::iter;

use flate2::{Compression, bufread::GzDecoder, write::GzEncoder};
use serde::{Deserialize, Serialize};
use tempfile::{NamedTempFile, TempDir, TempPath};

use super::presentation::Embedded;
use super::storage::{self, Backend};
use super::worker::Reader;
use super::{ApiError, Lease, STORAGE_TIMEOUT, upload, with_codec};
use crate::three_mf::{self, BlobKey, Limits, StagedPackage};

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub(super) struct Original {
    pub file_name: String,
    pub size: u64,
    pub sha256: BlobKey,
}

pub(super) struct StagedFile {
    pub parts: Option<StagedPackage>,
    pub embedded: Option<Embedded>,
    pub original: Original,
    pub content: File,
    archive: TempPath,
}

/// The exact bytes can identify a retry before we trust or decode a package.
/// Only a validated `StagedFile` can be stored.
pub(super) struct StagedOriginal {
    pub original: Original,
    content: File,
    archive: TempPath,
}

fn stage_package(
    input: &mut File,
    file_name: &str,
    limits: Limits,
) -> Result<Option<StagedPackage>, ApiError> {
    upload::has_3mf_extension(file_name)
        .then(|| three_mf::stage(Reader(input), limits).map_err(upload::stage_error))
        .transpose()
}

impl StagedOriginal {
    pub(super) fn capture(mut input: File, file_name: String) -> Result<Self, ApiError> {
        let size = input
            .metadata()
            .map_err(ApiError::local_cause("size upload"))?
            .len();
        let (sha256, archive) =
            stage_bytes(&mut input, size).map_err(ApiError::local_cause("stage original bytes"))?;
        Ok(Self {
            content: input,
            original: Original {
                file_name,
                size,
                sha256,
            },
            archive,
        })
    }

    pub(super) fn validate(mut self, limits: Limits) -> Result<StagedFile, ApiError> {
        let parts = stage_package(&mut self.content, &self.original.file_name, limits)?;
        self.finish(parts)
    }

    fn finish(mut self, parts: Option<StagedPackage>) -> Result<StagedFile, ApiError> {
        if self.original.size == 0 {
            return Err(ApiError::invalid("Choose a non-empty file."));
        }
        self.content
            .rewind()
            .map_err(ApiError::local_cause("rewind working copy"))?;
        let embedded = parts
            .as_ref()
            .map(|parts| Embedded::from_staged(parts, Some(self.original.size)));
        Ok(StagedFile {
            parts,
            embedded,
            original: self.original,
            content: self.content,
            archive: self.archive,
        })
    }
}

impl StagedFile {
    pub(super) fn stage(
        mut input: File,
        file_name: String,
        limits: Limits,
    ) -> Result<Self, ApiError> {
        // Ordinary saves have no import receipt to check before decoding.
        // Reject invalid packages before creating a second spool.
        let parts = stage_package(&mut input, &file_name, limits)?;
        StagedOriginal::capture(input, file_name)?.finish(parts)
    }

    /// Envelopes normally need no additional time; let large managed originals
    /// finish staging and both Storage readback checks without changing intake limits.
    pub(super) fn storage_deadline(&self, backend: &Backend) -> std::time::Duration {
        if !matches!(backend, Backend::Managed(_)) {
            return STORAGE_TIMEOUT;
        }
        let parts = self.parts.as_ref().map_or(0, |package| {
            package
                .manifest()
                .parts()
                .iter()
                .fold(0_u64, |sum, part| sum.saturating_add(part.size()))
        });
        super::managed::transfer_timeout(self.original.size.saturating_add(parts)) * 3
    }

    pub(super) async fn store(&self, backend: &Backend, lease: &Lease) -> Result<(), ApiError> {
        if let Some(parts) = &self.parts {
            store_parts(parts, backend, lease).await?;
        }
        let stored = backend
            .put_original(
                self.original.sha256,
                self.archive.to_owned(),
                self.original.size,
            )
            .await?;
        if !stored {
            self.original.verify(backend, lease).await?;
        }
        Ok(())
    }
}

async fn store_parts(
    parts: &StagedPackage,
    backend: &Backend,
    lease: &Lease,
) -> Result<(), ApiError> {
    let reused = backend.put(parts).await?;
    if reused.is_empty() {
        return Ok(());
    }
    // The validated manifest bounds the expanded bytes. Several part paths
    // may share one object: fetch and verify each reused digest only once.
    let sizes: BTreeMap<_, _> = parts
        .manifest()
        .parts()
        .iter()
        .filter(|part| reused.contains(&part.digest()))
        .map(|part| (part.digest(), part.size()))
        .collect();
    let limit = storage::compressed_limit(sizes.values().sum(), sizes.len());
    let spool = backend.fetch_blobs(sizes.keys().copied(), limit).await?;
    with_codec(lease.clone(), move || {
        for (key, size) in sizes {
            read_verified(&spool, key, size, io::sink())?;
        }
        Ok(())
    })
    .await
}

fn stage_bytes(input: &mut File, size: u64) -> Result<(BlobKey, TempPath), three_mf::Error> {
    input.rewind()?;
    let archive = NamedTempFile::new()?;
    // Use the same envelope as parts without recompressing opaque uploads.
    let mut gzip = GzEncoder::new(BufWriter::new(archive.as_file()), Compression::none());
    let digest = three_mf::copy_and_hash(&mut Reader(input), &mut gzip, "original", size)?;
    gzip.finish()?.flush()?;
    Ok((digest, archive.into_temp_path()))
}

fn read_verified(
    spool: &TempDir,
    key: BlobKey,
    size: u64,
    mut output: impl Write,
) -> Result<(), ApiError> {
    let input =
        storage::open_fetched(spool, key).map_err(ApiError::storage_cause("verify stored blob"))?;
    decode_blob(input, key, size, &mut output)
}

pub(super) fn decode_blob(
    input: File,
    key: BlobKey,
    size: u64,
    mut output: impl Write,
) -> Result<(), ApiError> {
    let invalid = || ApiError::storage("verify stored blob");
    let mut gzip = GzDecoder::new(BufReader::new(Reader(input)));
    let digest = three_mf::copy_and_hash(&mut Reader(&mut gzip), &mut output, "blob", size)
        .map_err(ApiError::storage_cause("verify stored blob"))?;
    if digest != key
        || !gzip
            .into_inner()
            .fill_buf()
            .map_err(ApiError::storage_cause("verify stored blob"))?
            .is_empty()
    {
        return Err(invalid());
    }
    Ok(())
}

impl Original {
    async fn fetch(&self, backend: &Backend) -> Result<TempDir, ApiError> {
        // The database stores signed lengths. Never trust a corrupt record
        // to overflow the compressed spool budget.
        if self.size == 0 || i64::try_from(self.size).is_err() {
            return Err(ApiError::storage("check original size"));
        }
        tokio::time::timeout(
            STORAGE_TIMEOUT,
            backend.fetch_blobs(
                iter::once(self.sha256),
                storage::compressed_limit(self.size, 1),
            ),
        )
        .await
        .map_err(|_elapsed| ApiError::storage("time out reading original"))?
    }

    pub(super) async fn verify(
        &self,
        backend: &Backend,
        lease: &Lease,
    ) -> Result<TempDir, ApiError> {
        let spool = self.fetch(backend).await?;
        let original = self.clone();
        with_codec(lease.clone(), move || {
            read_verified(&spool, original.sha256, original.size, io::sink())?;
            Ok(spool)
        })
        .await
    }

    pub(super) async fn copy_to(
        &self,
        source: &Backend,
        destination: &Backend,
        lease: &Lease,
    ) -> Result<(), ApiError> {
        if let (Backend::Managed(source), Backend::Managed(destination)) = (source, destination) {
            return source
                .copy_to(
                    destination,
                    super::managed::original_content(self),
                    self.sha256,
                )
                .await;
        }
        let spool = self.verify(source, lease).await?;
        destination
            .put_original(
                self.sha256,
                spool.path().join(self.sha256.to_string()),
                self.size,
            )
            .await?;
        drop(spool);
        self.verify(destination, lease).await?;
        Ok(())
    }
}

pub(super) async fn download(
    original: Original,
    backend: &Backend,
    lease: &Lease,
) -> Result<(File, u64), ApiError> {
    if let Backend::Managed(storage) = backend {
        return storage.download(&original).await;
    }
    let spool = original.fetch(backend).await?;
    with_codec(lease.clone(), move || {
        let mut output =
            tempfile::tempfile().map_err(ApiError::local_cause("create original spool"))?;
        read_verified(&spool, original.sha256, original.size, &mut output)?;
        output
            .rewind()
            .map_err(ApiError::local_cause("rewind original spool"))?;
        Ok((output, original.size))
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use zip::{ZipWriter, write::SimpleFileOptions};

    #[tokio::test(start_paused = true)]
    async fn processing_deadline_cancels_a_stalled_capture() {
        let (started, ready) = tokio::sync::oneshot::channel();
        let (release, wait) = std::sync::mpsc::channel::<()>();
        let task = tokio::spawn(with_codec((), move || {
            started.send(()).unwrap();
            let _ = wait.recv_timeout(std::time::Duration::from_secs(5));
            Ok(())
        }));
        ready.await.unwrap();
        tokio::time::advance(upload::UPLOAD_TIMEOUT + std::time::Duration::from_secs(1)).await;
        let result = task.await.unwrap();
        drop(release);
        assert_eq!(
            result.unwrap_err().0,
            axum::http::StatusCode::SERVICE_UNAVAILABLE
        );
    }

    #[tokio::test]
    async fn abandoned_capture_stops_before_reading_the_next_chunk() {
        let mut input = tempfile::tempfile().unwrap();
        input.set_len(1024 * 1024).unwrap();
        let (started, ready) = tokio::sync::oneshot::channel();
        let (release, wait) = std::sync::mpsc::channel();
        let (finished, result) = tokio::sync::oneshot::channel();
        let task = tokio::spawn(with_codec((), move || {
            started.send(()).unwrap();
            wait.recv().unwrap();
            let failed = stage_bytes(&mut input, 1024 * 1024).is_err();
            finished
                .send((failed, input.stream_position().unwrap()))
                .unwrap();
            Ok(())
        }));
        ready.await.unwrap();
        task.abort();
        assert!(matches!(task.await, Err(err) if err.is_cancelled()));
        release.send(()).unwrap();
        assert_eq!(result.await.unwrap(), (true, 0));
    }

    #[test]
    fn ordinary_saves_capture_profile_authorship_before_publication() {
        let mut zip = ZipWriter::new(tempfile::tempfile().unwrap());
        for (name, contents) in [
            ("[Content_Types].xml", "<Types/>"),
            ("_rels/.rels", "<Relationships/>"),
            (
                "3D/3dmodel.model",
                r#"<model><metadata name="ProfileAuthor">Pat</metadata></model>"#,
            ),
        ] {
            zip.start_file(name, SimpleFileOptions::default()).unwrap();
            zip.write_all(contents.as_bytes()).unwrap();
        }
        let file = zip.finish().unwrap();
        let staged = StagedFile::stage(file, "alternate.3mf".into(), Limits::default())
            .unwrap_or_else(|error| panic!("{}", error.1));
        let embedded = staged.embedded.unwrap();
        assert_eq!(embedded.profile_author.as_deref(), Some("Pat"));
        assert_eq!(embedded.creator, None);
    }
}
