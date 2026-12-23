use std::fs::File;
use std::io::{Seek, Write};

use prism3d_contracts::storage::objects_v1::{
    ByteStream, ObjectId, ObjectRef, Operation, OwnerId, StorageError,
};
use uuid::Uuid;

use crate::registry::buckets::{RemoteBucket, ScratchCharge};
use crate::s3::PutFailure;

use super::destination::Candidate;
use super::{file, uncertain};

// This provider does not grant a server-side immutable read lease. A private
// fully verified copy is mandatory and bounded independently of bucket quota.
const MAX_PRIVATE_COPY: u64 = 64 * 1024 * 1024;

pub(super) fn bound(bytes: u64) -> Result<(), StorageError> {
    if bytes > MAX_PRIVATE_COPY {
        return Err(StorageError::Capacity);
    }
    Ok(())
}

pub(super) async fn stage(
    remote: RemoteBucket,
    owner: OwnerId,
    reference: ObjectRef,
    source: &mut dyn ByteStream,
) -> Result<file::Stage, StorageError> {
    let bytes = reference.content.bytes;
    let (spool, charge) = match scratch(&remote, owner, bytes).await {
        Ok(copy) => copy,
        Err(error) => return Ok(file::Stage::Discarded(error)),
    };
    let mut scratch = ScratchUpload(Some((spool, charge)));
    if let Err(error) = file::copy(bytes, source, &mut scratch).await {
        return Ok(file::Stage::Discarded(error));
    }
    let (input, charge) = scratch.0.ok_or(StorageError::Uncertain)?;
    let stamp = stamp(&remote, reference.object);
    // The worker owns the scratch slot and custody until the bounded remote
    // operation finishes, even when a response is no longer awaited.
    let job = tokio::spawn(upload(remote, reference.object, input, bytes, charge));
    match job.await.map_err(uncertain)? {
        Ok(()) => Ok(file::Stage::Complete(stamp)),
        Err(PutFailure::BeforePut(error)) => Ok(file::Stage::Discarded(error)),
        Err(PutFailure::AfterAttempt(error)) => Err(error),
    }
}

async fn upload(
    remote: RemoteBucket,
    object: ObjectId,
    input: File,
    bytes: u64,
    charge: ScratchCharge,
) -> Result<(), PutFailure> {
    let bucket = remote.bucket.clone();
    finish_upload(remote, charge, bucket.put(object, input, bytes)).await
}

async fn finish_upload<T>(
    remote: RemoteBucket,
    charge: ScratchCharge,
    work: impl Future<Output = T>,
) -> T {
    let result = work.await;
    drop(remote);
    drop(charge);
    result
}

struct ScratchUpload(Option<(File, ScratchCharge)>);

impl file::StageSink for ScratchUpload {
    fn append<'a>(&'a mut self, chunk: &'a [u8]) -> Operation<'a, ()> {
        Box::pin(async move {
            let (mut file, permit) = self.0.take().ok_or(StorageError::Uncertain)?;
            let bytes = chunk.to_vec();
            // The worker owns the slot independently of the caller's future.
            // No queued write can outlive its scratch charge.
            self.0 = Some(
                file::blocking(move || {
                    file.write_all(&bytes).map_err(uncertain)?;
                    Ok((file, permit))
                })
                .await?,
            );
            Ok(())
        })
    }
}

pub(super) async fn readable<P: Send + 'static>(
    remote: RemoteBucket,
    owner: OwnerId,
    reference: ObjectRef,
    expected: file::Stamp,
    pin: P,
) -> Result<(Candidate, P), StorageError> {
    if stamp(&remote, reference.object) != expected {
        return Err(StorageError::Uncertain);
    }
    let (spool, charge) = scratch(&remote, owner, reference.content.bytes).await?;
    let job = tokio::spawn(async move {
        // Both protection and the scratch charge outlive request cancellation.
        let local = download(remote, reference, spool, charge).await?;
        Ok((local, pin))
    });
    job.await.map_err(uncertain)?
}

async fn download(
    remote: RemoteBucket,
    reference: ObjectRef,
    spool: File,
    charge: ScratchCharge,
) -> Result<Candidate, StorageError> {
    let mut output = tokio::fs::File::from_std(spool);
    let bytes = reference.content.bytes;
    let found = remote
        .bucket
        .get(reference.object, bytes, &mut output)
        .await;
    // Wait for the last local write even when the remote body failed.
    let mut file = output.into_std().await;
    match found {
        Ok(()) => (),
        // Storage has saved a candidate, so absence of its backing is a
        // discrepancy, not an absent owner record or a completed release.
        Err(StorageError::Missing) => return Err(StorageError::Uncertain),
        Err(error) => return Err(error),
    }
    file::blocking(move || {
        file.rewind().map_err(uncertain)?;
        if file::digest(&file, bytes)? != reference.content.sha256 {
            return Err(StorageError::Unverified);
        }
        let stamp = file::stamp(&file.metadata().map_err(uncertain)?);
        Ok(Candidate {
            file,
            bytes,
            stamp,
            _root: None,
            _scratch: Some(charge),
        })
    })
    .await
}

async fn scratch(
    remote: &RemoteBucket,
    owner: OwnerId,
    bytes: u64,
) -> Result<(File, ScratchCharge), StorageError> {
    bound(bytes)?;
    let charge = remote.scratch.charge(owner)?;
    file::blocking(move || {
        let file = tempfile::tempfile().map_err(uncertain)?;
        let available = u64::try_from(file::capacity(&file)?).map_err(uncertain)?;
        if available < bytes {
            return Err(StorageError::Capacity);
        }
        Ok((file, charge))
    })
    .await
}

fn stamp(remote: &RemoteBucket, object: ObjectId) -> file::Stamp {
    // With no overwrite or adoption, marker namespace + assigned key names the
    // candidate. It does not prove content: every remote open hashes the copy.
    let mut stamp = [0; 32];
    let object = Uuid::from(object);
    for (out, id) in stamp
        .as_chunks_mut::<16>()
        .0
        .iter_mut()
        .zip([remote.marker, object])
    {
        out.copy_from_slice(id.as_bytes());
    }
    stamp
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use tokio::sync::oneshot;

    use super::*;
    use crate::registry::buckets::{BucketCustody, ScratchPool};
    use crate::s3::{Bucket, Destination, S3Transport};

    struct Custody;
    impl BucketCustody for Custody {
        fn check(&self) -> Result<(), StorageError> {
            Ok(())
        }
    }

    #[tokio::test]
    async fn cancelling_the_upload_waiter_does_not_end_custody_or_scratch_while_work_runs() {
        let owner = Uuid::new_v4().into();
        let scratch = ScratchPool::default();
        let charge = scratch.charge(owner).unwrap();
        let _other = scratch.charge(owner).unwrap();
        let custody = Arc::new(Custody);
        let retained = Arc::downgrade(&custody);
        let marker = Uuid::new_v4();
        let address = Destination::new(
            "https://example.invalid",
            "us-east-1",
            "dedicated",
            S3Transport::Tls,
        )
        .unwrap();
        let remote = RemoteBucket {
            bucket: Bucket::new(&address, "fixture", "fixture", marker),
            marker,
            maximum: 8192,
            scratch: scratch.clone(),
            _custody: custody,
        };
        let (entered, ready) = oneshot::channel();
        let (resume, waiting) = oneshot::channel();
        let (finished, done) = oneshot::channel();
        let paused = async move {
            entered.send(()).unwrap();
            waiting.await.unwrap();
        };
        let task = tokio::spawn(async move {
            finish_upload(remote, charge, paused).await;
            finished.send(()).unwrap();
        });
        ready.await.unwrap();
        drop(task);
        assert!(retained.upgrade().is_some());
        assert_eq!(scratch.charge(owner).err(), Some(StorageError::Unavailable));
        resume.send(()).unwrap();
        done.await.unwrap();
        assert!(retained.upgrade().is_none());
        scratch.charge(owner).unwrap();
    }
}
