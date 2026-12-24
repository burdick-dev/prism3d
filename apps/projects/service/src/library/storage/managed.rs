use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, Seek};
use std::path::{Path, PathBuf};

use flate2::{Compression, write::GzEncoder};
use prism3d_contracts::storage::objects_v1::{
    ByteRange, ByteStream, Content, LocationId, ObjectRef, Operation, StorageError,
};
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};

use crate::database::Pool;
use crate::library::ApiError;
use crate::library::managed::{ManagedStorage, VerifiedReader, original_content, transfer_timeout};
use crate::library::original::{Original, decode_blob};
use crate::three_mf::{BlobKey, Manifest};

#[cfg(all(test, any(target_os = "linux", target_os = "macos")))]
mod tests;

// Temporary gzip files are a bridge to the 3MF codec, not persisted objects.
const CHUNK: usize = 16 * 1024;

#[derive(Clone)]
pub(in crate::library) struct BoundLocation {
    storage: ManagedStorage,
    location: LocationId,
    pool: Pool,
}

impl BoundLocation {
    pub(in crate::library) fn new(
        storage: ManagedStorage,
        location: LocationId,
        pool: Pool,
    ) -> Self {
        Self {
            storage,
            location,
            pool,
        }
    }

    pub(super) async fn check(&self) -> Result<(), ApiError> {
        self.storage
            .check_location(self.location)
            .await
            .map_err(ApiError::storage_cause(
                "verify selected Library destination",
            ))
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    pub(super) async fn workspace(&self) -> Result<prism3d_storage::registry::Workspace, ApiError> {
        self.storage
            .workspace(self.location)
            .await
            .map_err(ApiError::storage_cause("open enrolled Projects workspace"))
    }

    pub(super) async fn put_parts(
        &self,
        manifest: &Manifest,
        path: impl Fn(BlobKey) -> Result<PathBuf, ApiError>,
    ) -> Result<(), ApiError> {
        let parts: BTreeMap<_, _> = manifest
            .parts()
            .iter()
            .map(|part| (part.digest(), part.size()))
            .collect();
        for (key, size) in parts {
            self.put_gzip(key, size, path(key)?).await?;
        }
        Ok(())
    }

    pub(super) async fn put_gzip(
        &self,
        key: BlobKey,
        size: u64,
        path: PathBuf,
    ) -> Result<(), ApiError> {
        let content = Content {
            bytes: size,
            sha256: key.bytes(),
        };
        let file = blocking("decode staged blob", move || {
            let mut file = tempfile::tempfile().map_err(local_error)?;
            decode_blob(File::open(path).map_err(local_error)?, key, size, &mut file)?;
            file.rewind().map_err(local_error)?;
            Ok(file)
        })
        .await?;
        let mut bytes = Source(tokio::fs::File::from_std(file));
        self.put(content, &mut bytes).await
    }

    async fn put(&self, content: Content, bytes: &mut dyn ByteStream) -> Result<(), ApiError> {
        self.storage
            .put(&self.pool, self.location, content, bytes)
            .await
            .map_err(ApiError::storage_cause("publish Library object"))?;
        Ok(())
    }

    pub(in crate::library) async fn copy_to(
        &self,
        destination: &Self,
        content: Content,
        key: BlobKey,
    ) -> Result<(), ApiError> {
        let reference = self
            .storage
            .reference(&self.pool, self.location, content)
            .await
            .map_err(ApiError::storage_cause("resolve Library move source"))?;
        let mut verified = self.read(reference).await?;
        super::super::cleanup::expect_copy(&destination.pool, destination.location.into(), key)
            .await?;
        destination.put(content, &mut verified).await
    }

    pub(in crate::library) async fn download(
        &self,
        original: &Original,
    ) -> Result<(File, u64), ApiError> {
        let content = original_content(original);
        let operation = async {
            let reference = self
                .storage
                .reference(&self.pool, self.location, content)
                .await
                .map_err(ApiError::storage_cause("resolve Library original"))?;
            self.spool(reference).await
        };
        let file = tokio::time::timeout(transfer_timeout(content.bytes) * 2, operation)
            .await
            .map_err(ApiError::storage_cause("time out reading Library original"))??;
        Ok((file, content.bytes))
    }

    async fn lookup(&self, key: BlobKey) -> Result<ObjectRef, ApiError> {
        self.storage
            .by_digest(&self.pool, self.location, key.bytes())
            .await
            .map_err(ApiError::storage_cause("resolve Library part"))
    }

    pub(super) async fn fetch(
        &self,
        keys: impl Iterator<Item = BlobKey>,
        mut remaining: u64,
    ) -> Result<TempDir, ApiError> {
        let keys: Vec<_> = keys.collect();
        let references = self
            .storage
            .parts(&self.pool, self.location, &keys)
            .await
            .map_err(ApiError::storage_cause("resolve Library package parts"))?;
        let directory = blocking("create package spool", || {
            tempfile::tempdir().map_err(local_error)
        })
        .await?;
        for key in keys {
            let reference = references
                .get(&key.bytes())
                .copied()
                .ok_or_else(|| ApiError::storage("resolve Library package part"))?;
            if reference.content.bytes > remaining {
                return Err(ApiError::storage("bound package spool"));
            }
            let input = self.spool(reference).await?;
            let path = directory.path().join(key.to_string());
            remaining -= blocking("stage package part", move || {
                encode_file(input, &path, remaining)
            })
            .await?;
        }
        Ok(directory)
    }

    pub(super) async fn small(
        &self,
        key: BlobKey,
        maximum: u64,
    ) -> Result<Option<Vec<u8>>, ApiError> {
        let reference = self.lookup(key).await?;
        if reference.content.bytes > maximum {
            return Ok(None);
        }
        let bytes = self
            .encode_preview(reference, reference.content.bytes)
            .await?;
        Ok((bytes.len() as u64 <= maximum).then_some(bytes))
    }

    pub(super) async fn prefix(&self, key: BlobKey, maximum: u64) -> Result<Vec<u8>, ApiError> {
        let reference = self.lookup(key).await?;
        let length = reference.content.bytes.min(maximum);
        let mut encoded = self.encode_preview(reference, length).await?;
        if let Ok(maximum) = usize::try_from(maximum) {
            encoded.truncate(maximum);
        }
        Ok(encoded)
    }

    async fn encode_preview(&self, reference: ObjectRef, length: u64) -> Result<Vec<u8>, ApiError> {
        let mut bytes = Vec::new();
        let mut stream = self
            .storage
            .open(reference, ByteRange { offset: 0, length })
            .await
            .map_err(ApiError::storage_cause("open Library part"))?;
        read_into(&mut *stream, length, &mut bytes).await?;
        blocking("encode preview part", move || {
            use std::io::Write;
            let mut encoder = GzEncoder::new(Vec::new(), Compression::fast());
            encoder.write_all(&bytes).map_err(local_error)?;
            encoder.finish().map_err(local_error)
        })
        .await
    }

    async fn read(&self, reference: ObjectRef) -> Result<VerifiedReader, ApiError> {
        let content = reference.content;
        let reader = self
            .storage
            .open(
                reference,
                ByteRange {
                    offset: 0,
                    length: content.bytes,
                },
            )
            .await
            .map_err(ApiError::storage_cause("open Library object spool"))?;
        Ok(VerifiedReader::new(reader, content))
    }

    async fn spool(&self, reference: ObjectRef) -> Result<File, ApiError> {
        let mut stream = self.read(reference).await?;
        let file = blocking("create Library object spool", || {
            tempfile::tempfile().map_err(local_error)
        })
        .await?;
        let mut output = tokio::fs::File::from_std(file);
        read_into(&mut stream, reference.content.bytes, &mut output).await?;
        output
            .seek(io::SeekFrom::Start(0))
            .await
            .map_err(local_error)?;
        Ok(output.into_std().await)
    }
}

async fn read_into(
    stream: &mut dyn ByteStream,
    mut remaining: u64,
    output: &mut (impl AsyncWriteExt + Unpin),
) -> Result<(), ApiError> {
    let mut buffer = vec![0; CHUNK];
    let invalid = || ApiError::storage("check Library object stream length");
    loop {
        let limit = usize::try_from(remaining).unwrap_or(CHUNK).clamp(1, CHUNK);
        let count = stream
            .read(&mut buffer[..limit])
            .await
            .map_err(ApiError::storage_cause("read Library object bytes"))?;
        if count == 0 {
            return if remaining == 0 {
                Ok(())
            } else {
                Err(invalid())
            };
        }
        remaining = remaining.checked_sub(count as u64).ok_or_else(invalid)?;
        let bytes = buffer.get(..count).ok_or_else(invalid)?;
        output.write_all(bytes).await.map_err(local_error)?;
    }
}

fn encode_file(mut input: File, path: &Path, remaining: u64) -> Result<u64, ApiError> {
    let output = File::options()
        .create_new(true)
        .write(true)
        .open(path)
        .map_err(local_error)?;
    let mut encoder = GzEncoder::new(output, Compression::fast());
    io::copy(&mut super::super::worker::Reader(&mut input), &mut encoder).map_err(local_error)?;
    let output = encoder.finish().map_err(local_error)?;
    let size = output.metadata().map_err(local_error)?.len();
    (size <= remaining)
        .then_some(size)
        .ok_or_else(|| ApiError::storage("bound compressed package spool"))
}

struct Source(tokio::fs::File);

impl ByteStream for Source {
    fn read<'a>(&'a mut self, buffer: &'a mut [u8]) -> Operation<'a, usize> {
        Box::pin(async move {
            self.0.read(buffer).await.map_err(|error| {
                tracing::warn!(%error, "could not read staged Library bytes");
                StorageError::Unavailable
            })
        })
    }
}

async fn blocking<T: Send + 'static>(
    operation: &'static str,
    job: impl FnOnce() -> Result<T, ApiError> + Send + 'static,
) -> Result<T, ApiError> {
    super::super::worker::run((), operation, job).await?
}

fn local_error(error: io::Error) -> ApiError {
    ApiError::local_cause("prepare managed Library bytes")(error)
}
