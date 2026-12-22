//! A timeout drops the waiter, not a running `spawn_blocking` closure. Keep
//! the permit in the worker until it exits, but stop issuing reads once the
//! waiter goes away. A system call already in progress must still return.

use std::collections::HashMap;
use std::io::{self, Read, Seek, SeekFrom};
use std::sync::{Arc, Mutex, Weak};

use uuid::Uuid;

use super::ApiError;

tokio::task_local! {
    static WAITER: Weak<()>;
    static WATCHED: Arc<()>;
}

pub(super) async fn run<T: Send + 'static>(
    permit: impl Send + 'static,
    operation: &'static str,
    job: impl FnOnce() -> T + Send + 'static,
) -> Result<T, ApiError> {
    let waiter = Arc::new(());
    let signal = Arc::downgrade(&waiter);
    let watched = WATCHED.try_with(Arc::clone);
    tokio::task::spawn_blocking(move || {
        let _held = (permit, watched);
        WAITER.sync_scope(signal, job)
    })
    .await
    .map_err(|_| ApiError::internal(operation))
}

/// Background work that comes back to the same location. It leaves a location
/// alone while a worker it gave up on is still there, so a stalled folder holds
/// one worker instead of taking another on every pass.
#[derive(Clone, Default)]
pub(super) struct Watched(Arc<Mutex<HashMap<Uuid, Weak<()>>>>);

impl Watched {
    pub(super) async fn run<T>(
        &self,
        location: Uuid,
        work: impl Future<Output = Result<T, ApiError>>,
    ) -> Result<T, ApiError> {
        let token = Arc::new(());
        {
            let mut running = self.0.lock().expect("nothing panics while holding it");
            running.retain(|_, worker| worker.strong_count() > 0);
            if running.contains_key(&location) {
                return Err(ApiError::storage("wait for a stalled location"));
            }
            running.insert(location, Arc::downgrade(&token));
        }
        WATCHED.scope(token, work).await
    }
}

pub(super) struct Reader<R>(pub R);

impl<R: Read> Read for Reader<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if matches!(WAITER.try_with(Weak::strong_count), Ok(0)) {
            return Err(io::ErrorKind::TimedOut.into());
        }
        self.0.read(buf)
    }
}

impl<R: Seek> Seek for Reader<R> {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        self.0.seek(pos)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::StatusCode;

    async fn until_free(watched: &Watched, location: Uuid) {
        while watched.run(location, async { Ok(()) }).await.is_err() {
            tokio::task::yield_now().await;
        }
    }

    #[tokio::test]
    async fn a_stalled_location_is_left_alone_until_its_worker_returns() {
        let watched = Watched::default();
        let (stalled, healthy) = (Uuid::new_v4(), Uuid::new_v4());
        let (release, gate) = std::sync::mpsc::channel::<()>();
        let (started, reached) = tokio::sync::oneshot::channel();
        let job = run((), "stall", move || {
            started.send(()).unwrap();
            gate.recv().unwrap();
        });
        let give_up = async {
            tokio::select! {
                done = job => done,
                _ = reached => Err(ApiError::storage("give up")),
            }
        };
        assert!(watched.run(stalled, give_up).await.is_err());
        let attempt = |location| watched.run(location, async { Ok(()) });
        let skipped = attempt(stalled).await.unwrap_err();
        assert_eq!(skipped.0, StatusCode::SERVICE_UNAVAILABLE);
        assert!(attempt(healthy).await.is_ok());

        release.send(()).unwrap();
        let returned = until_free(&watched, stalled);
        tokio::time::timeout(std::time::Duration::from_secs(10), returned)
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn failed_worker_releases_its_permit_and_returns_a_generic_error() {
        let slots = Arc::new(tokio::sync::Semaphore::new(1));
        let permit = slots.clone().try_acquire_owned().unwrap();
        let result = run(permit, "decode", || panic!("private decoder details")).await;
        let ApiError(status, message) = result.unwrap_err();
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
        assert!(!message.contains("private"));
        assert!(slots.try_acquire().is_ok());
    }
}
