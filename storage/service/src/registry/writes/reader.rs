use std::collections::HashMap;
use std::io;
use std::os::unix::fs::FileExt;
use std::sync::{Arc, Mutex};

use prism3d_contracts::storage::objects_v1::{
    ByteRange, ByteStream, ObjectId, ObjectRef, Operation, OwnerId, StorageError,
};
use tokio::task::JoinHandle;

use super::destination::{Candidate, Destination};
use super::{file, uncertain};

const READ_CHUNK: usize = 16 * 1024;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct ReaderKey(OwnerId, ObjectId);

type Active = Arc<Mutex<HashMap<ReaderKey, usize>>>;

/// One registry counts all of its admitted reader leases. This is not a
/// cross-process fence or evidence that an object can be reclaimed.
#[derive(Default)]
pub(in crate::registry) struct Readers(Active);

impl Readers {
    /// Snapshot for the Admin overview, never a reclamation fence.
    pub(in crate::registry) fn count(&self) -> Result<usize, StorageError> {
        let leases = self.0.lock().map_err(uncertain)?;
        Ok(leases.values().copied().sum())
    }

    fn pin(&self, key: ReaderKey) -> Result<ReaderPin, StorageError> {
        let mut leases = self.0.lock().map_err(uncertain)?;
        let count = leases.entry(key).or_default();
        *count = count.checked_add(1).ok_or(StorageError::Unavailable)?;
        Ok(ReaderPin(self.0.clone(), key))
    }

    #[cfg(test)]
    pub(super) fn is_empty(&self) -> bool {
        self.0.lock().unwrap().is_empty()
    }
}

struct ReaderPin(Active, ReaderKey);

impl Drop for ReaderPin {
    fn drop(&mut self) {
        // A poisoned registry already refuses new pins.
        if let Ok(mut leases) = self.0.lock()
            && let Some(count) = leases.get_mut(&self.1)
        {
            *count -= 1;
            if *count == 0 {
                leases.remove(&self.1);
            }
        }
    }
}

struct Opened {
    candidate: Candidate,
    _pin: ReaderPin,
}

type ReadJob = JoinHandle<Result<Vec<u8>, StorageError>>;

pub(super) struct RangeReader {
    opened: Arc<Opened>,
    range: ByteRange,
    job: Option<ReadJob>,
}

impl RangeReader {
    pub(super) fn verified(
        readers: &Readers,
        owner: OwnerId,
        object: ObjectId,
        candidate: Candidate,
    ) -> Result<Self, StorageError> {
        let range = ByteRange {
            offset: 0,
            length: candidate.bytes,
        };
        let pin = readers.pin(ReaderKey(owner, object))?;
        Ok(Self::new(candidate, pin, range))
    }

    pub(super) async fn open(
        readers: &Readers,
        owner: OwnerId,
        destination: Destination,
        reference: ObjectRef,
        range: ByteRange,
        stamp: file::Stamp,
    ) -> Result<Self, StorageError> {
        let pin = readers.pin(ReaderKey(owner, reference.object))?;
        let (candidate, pin) = destination.readable(reference, stamp, pin).await?;
        Ok(Self::new(candidate, pin, range))
    }

    fn new(candidate: Candidate, pin: ReaderPin, range: ByteRange) -> Self {
        Self {
            opened: Arc::new(Opened {
                candidate,
                _pin: pin,
            }),
            range,
            job: None,
        }
    }

    async fn read_into(&mut self, buffer: &mut [u8]) -> Result<usize, StorageError> {
        let remaining = usize::try_from(self.range.length).unwrap_or(READ_CHUNK);
        let count = buffer.len().min(remaining).min(READ_CHUNK);
        if count == 0 {
            return Ok(0);
        }
        // Keep the same bounded job if the caller drops this read future. A
        // later read may supply a smaller buffer, but never skips bytes.
        let found = self
            .job
            .get_or_insert_with(|| start(&self.opened, self.range.offset, count, read_chunk))
            .await;
        self.job = None;
        let data = found.map_err(uncertain)??;
        let count = count.min(data.len());
        buffer[..count].copy_from_slice(&data[..count]);
        self.range.offset += count as u64;
        self.range.length -= count as u64;
        Ok(count)
    }
}

fn start(
    opened: &Arc<Opened>,
    offset: u64,
    count: usize,
    read: impl FnOnce(&Opened, u64, usize) -> Result<Vec<u8>, StorageError> + Send + 'static,
) -> ReadJob {
    let opened = Arc::clone(opened);
    tokio::task::spawn_blocking(move || read(&opened, offset, count))
}

impl ByteStream for RangeReader {
    fn read<'a>(&'a mut self, buffer: &'a mut [u8]) -> Operation<'a, usize> {
        Box::pin(self.read_into(buffer))
    }
}

impl Drop for RangeReader {
    fn drop(&mut self) {
        if let Some(job) = &self.job {
            // Queued work can stop now. A running job owns the FD and pin
            // until it exits, even though the stream no longer exists.
            job.abort();
        }
    }
}

fn read_chunk(opened: &Opened, offset: u64, count: usize) -> Result<Vec<u8>, StorageError> {
    let mut bytes = vec![0; count];
    opened
        .candidate
        .file
        .read_exact_at(&mut bytes, offset)
        .map_err(read_error)?;
    // Check before disclosing the buffer, even if the requested prefix fit
    // after a truncation or mutation elsewhere in the file.
    file::confirm(
        &opened.candidate.file,
        opened.candidate.bytes,
        opened.candidate.stamp,
    )?;
    Ok(bytes)
}

fn read_error(error: io::Error) -> StorageError {
    if error.kind() == io::ErrorKind::UnexpectedEof {
        StorageError::Unverified
    } else {
        tracing::warn!(%error, "cannot read local object range");
        StorageError::Unavailable
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use prism3d_contracts::storage::objects_v1::{Content, Operation};
    use tokio::sync::oneshot;
    use uuid::Uuid;

    use super::*;

    const BYTES: &[u8] = b"0123456789";

    struct Source(&'static [u8]);

    impl ByteStream for Source {
        fn read<'a>(&'a mut self, buffer: &'a mut [u8]) -> Operation<'a, usize> {
            Box::pin(async move {
                let (head, tail) = self.0.split_at(buffer.len().min(self.0.len()));
                buffer[..head.len()].copy_from_slice(head);
                self.0 = tail;
                Ok(head.len())
            })
        }
    }

    async fn fixture(readers: &Readers) -> (tempfile::TempDir, RangeReader) {
        let temp = tempfile::tempdir().unwrap();
        let root = crate::directory(&temp.path().canonicalize().unwrap()).unwrap();
        let owner = Uuid::new_v4().into();
        let object = Uuid::new_v4().into();
        let bytes = BYTES.len() as u64;
        let file::Stage::Complete(stamp) =
            file::stage(root.try_clone().unwrap(), object, bytes, &mut Source(BYTES))
                .await
                .unwrap()
        else {
            panic!("test setup must produce a complete candidate");
        };
        let reference = ObjectRef {
            object,
            content: Content {
                bytes,
                sha256: [0; 32],
            },
        };
        let range = ByteRange {
            offset: 1,
            length: 7,
        };
        let reader = RangeReader::open(
            readers,
            owner,
            Destination::Local(root),
            reference,
            range,
            stamp,
        )
        .await
        .unwrap();
        (temp, reader)
    }

    fn pause(reader: &mut RangeReader) -> (oneshot::Receiver<()>, mpsc::Sender<()>) {
        let (entered, waiting) = oneshot::channel();
        let (resume, until) = mpsc::channel();
        reader.job = Some(start(
            &reader.opened,
            reader.range.offset,
            7,
            move |opened, offset, count| {
                entered.send(()).unwrap();
                until.recv().unwrap();
                read_chunk(opened, offset, count)
            },
        ));
        (waiting, resume)
    }

    #[tokio::test]
    async fn cancelling_a_read_keeps_the_cursor_and_reuses_only_the_bounded_job() {
        let readers = Readers::default();
        let (_temp, mut reader) = fixture(&readers).await;
        let (armed, resume) = pause(&mut reader);
        let mut abandoned = [0; 7];
        tokio::select! {
            result = reader.read(&mut abandoned) => panic!("reader should be at the barrier: {result:?}"),
            result = armed => result.unwrap(),
        }
        assert_eq!(abandoned, [0; 7]);
        resume.send(()).unwrap();
        let mut shorter = [0; 2];
        assert_eq!(reader.read(&mut shorter).await.unwrap(), 2);
        assert_eq!(&shorter, b"12");
        let mut remainder = [0; 5];
        assert_eq!(reader.read(&mut remainder).await.unwrap(), 5);
        assert_eq!(&remainder, b"34567");
        drop(reader);
        assert!(readers.0.lock().unwrap().is_empty());
    }

    #[test]
    fn dropping_the_stream_does_not_release_the_pin_while_the_worker_is_running() {
        let readers = Readers::default();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let (_temp, exclusive) = runtime.block_on(async {
            let (temp, mut reader) = fixture(&readers).await;
            // Open independently: a cloned descriptor shares the same lock.
            let entry = std::fs::read_dir(temp.path())
                .unwrap()
                .next()
                .unwrap()
                .unwrap();
            let exclusive = std::fs::File::open(entry.path()).unwrap();
            let (armed, resume) = pause(&mut reader);
            armed.await.unwrap();
            drop(reader);
            let pins = readers.0.lock().unwrap().values().copied().sum::<usize>();
            let blocked = exclusive.try_lock();
            resume.send(()).unwrap();
            assert_eq!(pins, 1);
            assert!(matches!(blocked, Err(std::fs::TryLockError::WouldBlock)));
            (temp, exclusive)
        });
        // Runtime shutdown waits for its blocking worker, unlike stream drop.
        drop(runtime);
        exclusive.try_lock().unwrap();
        assert!(readers.0.lock().unwrap().is_empty());
    }

    #[test]
    fn after_open_read_errors_distinguish_truncation_and_unavailability() {
        assert_eq!(
            read_error(io::ErrorKind::UnexpectedEof.into()),
            StorageError::Unverified
        );
        assert_eq!(
            read_error(io::ErrorKind::PermissionDenied.into()),
            StorageError::Unavailable
        );
    }
}
