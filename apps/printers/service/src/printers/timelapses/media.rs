//! Retained clip reads for both Admin playback and the encoder. Only Machines
//! selects a ready clip; a stream cannot resolve a different revision.
mod store;

use std::ops::Range;

use prism3d_contracts::storage::objects_v1::{
    ByteRange, ByteStream, Content, ObjectRef, Operation, StorageError,
};

use super::{ClipStorage, MAX_VIDEO};
use crate::database::Pool;
pub(super) use store::Video;

// Keep the same bounded reads for HTTP and the encoder's private file.
const CHUNK_SIZE: usize = 512 * 1024;

impl Video {
    pub(super) async fn open(
        self,
        pool: Pool,
        storage: Option<&ClipStorage>,
        bytes: Range<i32>,
    ) -> Result<ClipReader, StorageError> {
        if bytes.start < 0 || bytes.is_empty() || bytes.end > self.size {
            return Err(StorageError::InvalidRange);
        }
        let remaining = bytes.len();
        if let Some(object) = self.media_id {
            let storage = storage.ok_or(StorageError::Unavailable)?;
            let reference = ObjectRef {
                object: object.into(),
                content: Content {
                    bytes: u64::try_from(self.size)
                        .map_err(|_negative| StorageError::Unverified)?,
                    sha256: self
                        .sha256
                        .and_then(|digest| digest.try_into().ok())
                        .ok_or(StorageError::Unverified)?,
                },
            };
            let range = ByteRange {
                offset: u64::try_from(bytes.start)
                    .map_err(|_negative| StorageError::InvalidRange)?,
                length: remaining as u64,
            };
            return ClipReader::new(storage.open(reference, range).await?, remaining);
        }
        ClipReader::new(
            Box::new(Inline {
                pool,
                video: self,
                bytes,
            }),
            remaining,
        )
    }
}

/// The legacy database is the only backing until the owner has committed
/// a Storage reference. Do not keep a database connection between reads.
struct Inline {
    pool: Pool,
    video: Video,
    bytes: Range<i32>,
}

impl ByteStream for Inline {
    fn read<'a>(&'a mut self, buffer: &'a mut [u8]) -> Operation<'a, usize> {
        Box::pin(async move {
            let length = self.bytes.len().min(buffer.len()).min(CHUNK_SIZE);
            if length == 0 {
                return Ok(0);
            }
            let count = i32::try_from(length).map_err(|_overflow| StorageError::InvalidRange)?;
            let data = self
                .video
                .chunk(&self.pool, self.bytes.start..self.bytes.start + count)
                .await
                .map_err(|error| {
                    tracing::warn!(%error, "cannot read timelapse bytes");
                    StorageError::Unavailable
                })?
                .ok_or(StorageError::Conflict)?;
            if data.len() != length {
                return Err(StorageError::Unverified);
            }
            buffer[..length].copy_from_slice(&data);
            self.bytes.start += count;
            Ok(length)
        })
    }
}

pub(super) struct ClipReader {
    stream: Box<dyn ByteStream>,
    remaining: usize,
}

impl ClipReader {
    pub(super) fn new(stream: Box<dyn ByteStream>, remaining: usize) -> Result<Self, StorageError> {
        if !(1..=MAX_VIDEO).contains(&remaining) {
            return Err(StorageError::Unverified);
        }
        Ok(Self { stream, remaining })
    }

    /// A short read can be normal (Storage may return less than a frame).
    /// EOF before the selected range is complete must fail both consumers.
    pub(super) async fn next(&mut self) -> Result<Option<Vec<u8>>, StorageError> {
        if self.remaining == 0 {
            return Ok(None);
        }
        let mut chunk = vec![0; self.remaining.min(CHUNK_SIZE)];
        let mut rest = chunk.as_mut_slice();
        while !rest.is_empty() {
            let n = self.stream.read(rest).await?;
            if n == 0 || n > rest.len() {
                return Err(StorageError::Unverified);
            }
            rest = &mut rest[n..];
        }
        // A longer stream is not the selected range either. Reject it before
        // returning the last bytes to the HTTP client or the encoder.
        if chunk.len() == self.remaining && self.stream.read(&mut [0]).await? != 0 {
            return Err(StorageError::Unverified);
        }
        self.remaining -= chunk.len();
        Ok(Some(chunk))
    }
}
