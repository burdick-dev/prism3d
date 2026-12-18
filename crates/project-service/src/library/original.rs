//! An original identifies the uploaded container bytes, independently of the
//! package manifest. Never reconstruct it from parts or reopen the Inbox path.

use std::fs::File;
use std::io::{self, BufRead, BufReader, BufWriter, Seek, SeekFrom, Write};
use std::iter;

use axum::extract::rejection::PathRejection;
use axum::extract::{Path, State};
use axum::response::Response;
use flate2::{Compression, bufread::GzDecoder, write::GzEncoder};
use serde::{Deserialize, Serialize};
use tempfile::{NamedTempFile, TempDir, TempPath};
use uuid::Uuid;

use super::storage::{self, Backend};
use super::{ApiError, Lease, Library, STORAGE_TIMEOUT, settings, store, upload, with_codec};
use crate::Profile;
use crate::three_mf::{self, BlobKey, Limits, StagedPackage};

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub(super) struct Original {
    file_name: String,
    size: u64,
    sha256: BlobKey,
}

pub(super) struct Package {
    pub parts: StagedPackage,
    pub original: Original,
    archive: TempPath,
}

impl Package {
    pub(super) fn stage(
        mut input: File,
        file_name: String,
        limits: Limits,
    ) -> Result<Self, ApiError> {
        let parts = three_mf::stage(&mut input, limits).map_err(upload::stage_error)?;
        let (sha256, size, archive) =
            stage_archive(input).map_err(|_| ApiError::local("stage original archive"))?;
        Ok(Self {
            parts,
            original: Original {
                file_name,
                size,
                sha256,
            },
            archive,
        })
    }

    pub(super) fn size(&self) -> u64 {
        self.original.size
    }

    pub(super) async fn store(
        &self,
        backend: &Backend,
        limits: Limits,
        lease: &Lease,
    ) -> Result<(), ApiError> {
        backend.put(&self.parts).await?;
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

fn stage_archive(mut input: File) -> Result<(BlobKey, u64, TempPath), three_mf::Error> {
    let size = input.seek(SeekFrom::End(0))?;
    input.rewind()?;
    let archive = NamedTempFile::new()?;
    // ZIP data is already compressed. Use the same gzip envelope and SHA-256
    // namespace as parts without doing a second expensive compression pass.
    let mut gzip = GzEncoder::new(BufWriter::new(archive.as_file()), Compression::none());
    let digest = three_mf::copy_and_hash(&mut input, &mut gzip, "original", size)?;
    gzip.finish()?.flush()?;
    Ok((digest, size, archive.into_temp_path()))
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
        let input = storage::open_spooled(&spool.path().join(self.sha256.to_string()))
            .map_err(|_| invalid())?;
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
    State(state): State<Library>,
    profile: Profile,
    path: Result<Path<(Uuid, Uuid)>, PathRejection>,
) -> Result<Response, ApiError> {
    let Path((project, revision)) = path.map_err(|_| ApiError::not_found())?;
    let lease = state.begin_transfer()?;
    let record = store::revision(&state.pool, profile.0, project, revision)
        .await?
        .ok_or_else(ApiError::not_found)?;
    let original = record.original.ok_or_else(ApiError::not_found)?.0;
    let backend = settings::reader(&state, record.location_id).await?;
    let spool = tokio::time::timeout(STORAGE_TIMEOUT, original.fetch(&backend, state.limits))
        .await
        .map_err(|_| ApiError::storage("time out reading original"))??;
    let (file, original) = with_codec(lease.clone(), move || {
        let mut output =
            tempfile::tempfile().map_err(|_| ApiError::local("create original spool"))?;
        original.read(&spool, &mut output)?;
        output
            .rewind()
            .map_err(|_| ApiError::local("rewind original spool"))?;
        Ok((output, original))
    })
    .await?;
    Ok(super::attachment_response(
        file,
        original.size,
        &original.file_name,
        lease,
    ))
}
