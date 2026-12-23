//! The owner-facing lifecycle for managed immutable bytes. No registry
//! administration, backend handles or snapshot coordinator.

mod authority;

use std::future::Future;
use std::pin::Pin;

use crate::ids::uuid_id;

pub use authority::{OwnerAccess, OwnerGrant, bind_owner};

/// Version of this in-process interface.
pub const VERSION: u16 = 1;

uuid_id!(
    /// Durable module identity within this installation's Storage registry.
    OwnerId
);
uuid_id!(
    /// Storage-assigned identity of one immutable byte version, not its placement.
    ObjectId
);
uuid_id!(
    /// Stable identity of a registered destination, not its name or address.
    LocationId
);
uuid_id!(
    /// Owner-journaled key for one reservation through publication or abandonment.
    WriteId
);
uuid_id!(
    /// Owner-journaled key for release of one exact published reference.
    ReleaseId
);

/// Size and SHA-256 of the logical bytes, not of a backend's encoding.
/// These are integrity evidence only.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Content {
    pub bytes: u64,
    pub sha256: [u8; 32],
}

/// The durable owner reference returned by publication. Storage checks it
/// against its own record; constructing or possessing it grants no access.
/// V1 never changes the bytes under an object ID, including during a move.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ObjectRef {
    pub object: ObjectId,
    pub content: Content,
}

/// An exact bound destination and expected content, never a mutable default.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WriteRequest {
    pub id: WriteId,
    pub location: LocationId,
    pub content: Content,
}

/// Verified durable progress of one write. A publication receipt records a
/// past commit; it is not a current availability or retention check.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WriteStatus {
    Reserved,
    Staged,
    Verified,
    Published(ObjectRef),
    Abandoned,
}

/// One named, irrevocable release of the live owner reference, not a delete.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReleaseRequest {
    pub id: ReleaseId,
    pub reference: ObjectRef,
}

/// An exact range in logical bytes. An empty range may start at EOF.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ByteRange {
    pub offset: u64,
    pub length: u64,
}

impl ByteRange {
    /// Check against Storage's authoritative byte count before opening a read.
    #[must_use]
    pub fn fits(self, object_bytes: u64) -> bool {
        self.offset
            .checked_add(self.length)
            .is_some_and(|end| end <= object_bytes)
    }
}

/// Classify the outcome without needing to parse backend error messages.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum StorageError {
    #[error("the release grant is not authorized")]
    Forbidden,
    #[error("Storage or the bound destination cannot be reached or checked")]
    Unavailable,
    #[error("verified absence in the authorized scope")]
    Missing,
    #[error("the reachable destination is not the registered root or bucket")]
    WrongRoot,
    #[error("the operation result, binding or ownership cannot be established")]
    Uncertain,
    #[error("the request conflicts with its saved binding or lifecycle state")]
    Conflict,
    #[error("the bytes do not match the expected content")]
    Unverified,
    #[error("the range is outside the object's logical bytes")]
    InvalidRange,
    #[error("the destination cannot grant the requested reservation")]
    Capacity,
}

/// Object-safe asynchronous operation of a release-wired port.
pub type Operation<'a, T> = Pin<Box<dyn Future<Output = Result<T, StorageError>> + Send + 'a>>;

/// Logical byte stream for staging or reading. A Storage read keeps its
/// reader protection until the stream is dropped (and backend work has stopped).
pub trait ByteStream: Send {
    /// With a nonempty buffer, copy at most its length, returning zero only
    /// at EOF. A Storage read must error on truncation, not report early EOF.
    fn read<'a>(&'a mut self, buffer: &'a mut [u8]) -> Operation<'a, usize>;
}

/// Recheck exactly the selected destination without granting byte access.
/// This is not a reservation, a default selector, or an Admin capability.
pub trait LocationVerifier: Send + Sync {
    /// Verify the saved destination identity in the calling owner's scope.
    /// Returns no path, credentials, storage handle or reference.
    fn check_location<'a>(
        &'a self,
        grant: &'a OwnerGrant,
        location: LocationId,
    ) -> Operation<'a, ()>;
}

/// Storage verifies the grant before lookup, validation or disclosure. The
/// owning module authorizes use of its own domain records; this is not a
/// delegation port for end users, other modules, or location administrators.
pub trait ManagedObjects: Send + Sync {
    /// Reserve capacity at the specified location. Exact retries return the
    /// saved progress; a changed request under this ID conflicts.
    fn reserve<'a>(
        &'a self,
        grant: &'a OwnerGrant,
        request: WriteRequest,
    ) -> Operation<'a, WriteStatus>;

    /// Consume a complete stream into private staging for a reserved write.
    /// A partial or concurrent stage is never a readable object.
    /// Do not repeat an ambiguous stage before reconciling the write status.
    fn stage<'a>(
        &'a self,
        grant: &'a OwnerGrant,
        id: WriteId,
        bytes: &'a mut dyn ByteStream,
    ) -> Operation<'a, ()>;

    /// Verify the staged bytes at the bound destination against size and
    /// SHA-256, including any reused bytes. Do not expose an owner reference.
    fn verify<'a>(&'a self, grant: &'a OwnerGrant, id: WriteId) -> Operation<'a, ()>;

    /// Durably publish the exact verified bytes and make the reference readable
    /// to its owner. Retry returns the original receipt, never a new reference.
    fn publish<'a>(&'a self, grant: &'a OwnerGrant, id: WriteId) -> Operation<'a, ObjectRef>;

    /// Reconcile a lost response without changing state. Do not convert an
    /// unknown outcome or a divergent history to `Missing`.
    fn write_status<'a>(&'a self, grant: &'a OwnerGrant, id: WriteId)
    -> Operation<'a, WriteStatus>;

    /// Record that the owner will not complete this unpublished write.
    /// An exact retry succeeds; a published write must use `release` instead.
    fn abandon<'a>(&'a self, grant: &'a OwnerGrant, id: WriteId) -> Operation<'a, ()>;

    /// Open the exact live reference and acquire reader protection in the same
    /// decision. Deliver only the requested logical range; never follow a default.
    fn open_range<'a>(
        &'a self,
        grant: &'a OwnerGrant,
        reference: ObjectRef,
        range: ByteRange,
    ) -> Operation<'a, Box<dyn ByteStream>>;

    /// Record the owner's release of this exact reference, not permission to
    /// reclaim bytes. An exact retry returns the saved result; a changed
    /// reference under the same request ID conflicts.
    fn release<'a>(&'a self, grant: &'a OwnerGrant, request: ReleaseRequest) -> Operation<'a, ()>;
}
