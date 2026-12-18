//! Every upload retains its exact bytes. Only a 3MF also has a part manifest.
//! Never reconstruct an original from parts or reopen the Inbox path.

use std::fs::File;
use std::io::{self, BufRead, BufReader, BufWriter, Seek, Write};
use std::iter;

use flate2::{Compression, bufread::GzDecoder, write::GzEncoder};
use serde::{Deserialize, Serialize};
use tempfile::{NamedTempFile, TempDir, TempPath};

use super::storage::{self, Backend};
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
    pub original: Original,
    pub content: File,
    archive: TempPath,
}

impl StagedFile {
    pub(super) fn stage(
        mut input: File,
        file_name: String,
        limits: Limits,
    ) -> Result<Self, ApiError> {
        let size = input
            .metadata()
            .map_err(|_| ApiError::local("size upload"))?
            .len();
        if size == 0 {
            return Err(ApiError::invalid("Choose a non-empty file."));
        }
        if size > limits.archive_bytes {
            return Err(ApiError::size_limit());
        }
        let parts = upload::has_3mf_extension(&file_name)
            .then(|| three_mf::stage(&mut input, limits).map_err(upload::stage_error))
            .transpose()?;
        let (sha256, archive) =
            stage_bytes(&mut input, size).map_err(|_| ApiError::local("stage original bytes"))?;
        input
            .rewind()
            .map_err(|_| ApiError::local("rewind working copy"))?;
        Ok(Self {
            parts,
            content: input,
            original: Original {
                file_name,
                size,
                sha256,
            },
            archive,
        })
    }

    pub(super) fn package(&self) -> Result<&StagedPackage, ApiError> {
        self.parts
            .as_ref()
            .ok_or_else(|| ApiError::invalid("Choose a 3MF package."))
    }

    pub(super) async fn store(
        &self,
        backend: &Backend,
        limits: Limits,
        lease: &Lease,
    ) -> Result<(), ApiError> {
        if let Some(parts) = &self.parts {
            backend.put(parts).await?;
        }
        let stored = backend
            .put_original(
                self.original.sha256,
                self.archive.to_owned(),
                self.original.size,
            )
            .await?;
        if !stored {
            self.original.verify(backend, limits, lease).await?;
        }
        Ok(())
    }
}

fn stage_bytes(input: &mut File, size: u64) -> Result<(BlobKey, TempPath), three_mf::Error> {
    input.rewind()?;
    let archive = NamedTempFile::new()?;
    // Use the same envelope as parts without recompressing opaque uploads.
    let mut gzip = GzEncoder::new(BufWriter::new(archive.as_file()), Compression::none());
    let digest = three_mf::copy_and_hash(input, &mut gzip, "original", size)?;
    gzip.finish()?.flush()?;
    Ok((digest, archive.into_temp_path()))
}

impl Original {
    async fn fetch(&self, backend: &Backend, limits: Limits) -> Result<TempDir, ApiError> {
        if !(1..=limits.archive_bytes).contains(&self.size) {
            return Err(ApiError::storage("check original size"));
        }
        backend
            .fetch_blobs(
                iter::once(self.sha256),
                storage::compressed_limit(self.size, 1),
            )
            .await
    }

    fn read(&self, spool: &TempDir, mut output: impl Write) -> Result<(), ApiError> {
        let invalid = || ApiError::storage("verify original archive");
        let input = storage::open_fetched(spool, self.sha256).map_err(|_| invalid())?;
        let mut gzip = GzDecoder::new(BufReader::new(input));
        let digest = three_mf::copy_and_hash(&mut gzip, &mut output, "original", self.size)
            .map_err(|_| invalid())?;
        if digest != self.sha256
            || !gzip
                .into_inner()
                .fill_buf()
                .map_err(|_| invalid())?
                .is_empty()
        {
            return Err(invalid());
        }
        Ok(())
    }

    async fn verify(
        &self,
        backend: &Backend,
        limits: Limits,
        lease: &Lease,
    ) -> Result<TempDir, ApiError> {
        let spool = self.fetch(backend, limits).await?;
        let original = self.clone();
        with_codec(lease.clone(), move || {
            original.read(&spool, io::sink())?;
            Ok(spool)
        })
        .await
    }

    pub(super) async fn copy_to(
        &self,
        source: &Backend,
        destination: &Backend,
        limits: Limits,
        lease: &Lease,
    ) -> Result<(), ApiError> {
        let spool = self.verify(source, limits, lease).await?;
        destination
            .put_original(
                self.sha256,
                spool.path().join(self.sha256.to_string()),
                self.size,
            )
            .await?;
        drop(spool);
        self.verify(destination, limits, lease).await?;
        Ok(())
    }
}

pub(super) async fn download(
    original: Original,
    backend: &Backend,
    limits: Limits,
    lease: &Lease,
) -> Result<(File, u64), ApiError> {
    let spool = tokio::time::timeout(STORAGE_TIMEOUT, original.fetch(backend, limits))
        .await
        .map_err(|_| ApiError::storage("time out reading original"))??;
    with_codec(lease.clone(), move || {
        let mut output =
            tempfile::tempfile().map_err(|_| ApiError::local("create original spool"))?;
        original.read(&spool, &mut output)?;
        output
            .rewind()
            .map_err(|_| ApiError::local("rewind original spool"))?;
        Ok((output, original.size))
    })
    .await
}
