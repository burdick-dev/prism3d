//! A timeout drops the waiter, not a running `spawn_blocking` closure. Keep
//! the permit in the worker until it exits, but stop issuing reads once the
//! waiter goes away. A system call already in progress must still return.

use std::io::{self, Read, Seek, SeekFrom};
use std::sync::{Arc, Weak};

use super::ApiError;

tokio::task_local! {
    static WAITER: Weak<()>;
}

pub(super) async fn run<T: Send + 'static>(
    permit: impl Send + 'static,
    operation: &'static str,
    job: impl FnOnce() -> T + Send + 'static,
) -> Result<T, ApiError> {
    let waiter = Arc::new(());
    let signal = Arc::downgrade(&waiter);
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        WAITER.sync_scope(signal, job)
    })
    .await
    .map_err(|_| ApiError::internal(operation))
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
