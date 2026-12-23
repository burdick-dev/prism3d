//! A fixed number of slots bounds how many transfers or scans run at once.

use std::sync::Arc;

use tokio::sync::Semaphore;

use super::{ApiError, Lease};

/// Take a slot without waiting. `busy` is the answer when none is free.
pub(super) fn take(slots: &Arc<Semaphore>, busy: ApiError) -> Result<Lease, ApiError> {
    slots
        .clone()
        .try_acquire_owned()
        .map(Arc::new)
        .or(Err(busy))
}

#[cfg(test)]
mod tests {
    use axum::http::StatusCode;

    use super::*;

    const BUSY: ApiError = ApiError(StatusCode::SERVICE_UNAVAILABLE, "busy");

    #[test]
    fn work_holds_its_slot_until_it_ends_and_others_are_told_it_is_busy() {
        let slots = Arc::new(Semaphore::new(1));
        let first = take(&slots, BUSY).expect("the only slot is free");
        assert_eq!(take(&slots, BUSY).err(), Some(BUSY));
        drop(first);
        assert!(take(&slots, BUSY).is_ok());
    }
}
