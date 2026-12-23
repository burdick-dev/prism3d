use std::{future::Future, pin::Pin};

use crate::binding::Binding;
use crate::storage::objects_v1::OwnerId;

use super::{
    Artifact, ObjectPin, OwnerCapture, OwnerImage, PinRequest, SnapshotError, SnapshotKey, Status,
    StoragePins,
};

/// Process-local proof of one exact action. Possession of a snapshot ID,
/// artifact descriptor or manifest cannot produce a registered proof.
///
/// ```compile_fail
/// use prism3d_contracts::snapshots_v1::{Grant, HandoffScope};
/// fn forge(scope: HandoffScope) -> Grant<HandoffScope> { scope.into() }
/// ```
pub struct Grant<S> {
    binding: Binding,
    scope: S,
}

/// Minting half of a release-wired pair held by trusted admission or Host
/// coordination, not by ordinary callers or participating domain adapters.
pub struct ScopeIssuer<S> {
    binding: Binding,
    scope: std::marker::PhantomData<fn(S)>,
}

/// Verifying half installed at one receiving port; never shared across
/// installations or across the instance of each owner's port.
pub struct ScopeAccess<S> {
    binding: Binding,
    scope: std::marker::PhantomData<fn() -> S>,
}

/// Bind the trusted issuer and verifier at composition. Restart requires a
/// fresh binding, even if the installation, owner and captured bytes survive.
#[must_use]
pub fn bind_scope<S>() -> (ScopeIssuer<S>, ScopeAccess<S>) {
    let binding = Binding::new();
    (
        ScopeIssuer {
            binding: binding.clone(),
            scope: std::marker::PhantomData,
        },
        ScopeAccess {
            binding,
            scope: std::marker::PhantomData,
        },
    )
}

impl<S> ScopeIssuer<S> {
    /// Issue only after establishing current authority for this exact scope.
    /// This proves provenance and scope, not continuing admission or revocation.
    #[must_use]
    pub fn issue(&self, scope: S) -> Grant<S> {
        Grant {
            binding: self.binding.clone(),
            scope,
        }
    }
}

impl<S: Eq> ScopeAccess<S> {
    /// Verify the registered proof before lookup, validation or disclosure.
    ///
    /// # Errors
    /// Returns `Forbidden` for a different binding or scope.
    pub fn authorize(&self, grant: &Grant<S>, expected: &S) -> Result<(), SnapshotError> {
        if self.binding.matches(&grant.binding) && &grant.scope == expected {
            Ok(())
        } else {
            Err(SnapshotError::Forbidden)
        }
    }
}

/// Authorized operation at the Host handoff, including the exact read target.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HandoffAction {
    Request,
    Status,
    Open(Artifact),
    Release,
}

/// Handoff authority is for one action at one point in one installation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HandoffScope {
    pub key: SnapshotKey,
    pub action: HandoffAction,
}

/// Authorized operation at one participating data owner's private port.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OwnerAction {
    Capture,
    Open(OwnerImage),
    Release,
}

/// Host coordination authority for one snapshot and one registered owner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OwnerScope {
    pub key: SnapshotKey,
    pub owner: OwnerId,
    pub action: OwnerAction,
}

/// Host coordination authority for exactly this pin set, pinned read or
/// release. It cannot authorize ordinary owner Storage operations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StorageScope {
    Pin(PinRequest),
    Open { key: SnapshotKey, pin: ObjectPin },
    Release(SnapshotKey),
}

/// Object-safe asynchronous operation of a release-wired snapshot port.
pub type Operation<'a, T> = Pin<Box<dyn Future<Output = Result<T, SnapshotError>> + Send + 'a>>;

/// Exact immutable bytes for a manifest entry. Dropping or terminating a
/// reader releases protection only after backend work has actually stopped.
pub trait SnapshotBytes: Send {
    /// Copy into a nonempty buffer, returning zero only at the exact EOF.
    ///
    /// # Errors
    /// Report truncation, byte mismatch or an unavailable version, never a
    /// successful short read or bytes from a substitute.
    fn read<'a>(&'a mut self, buffer: &'a mut [u8]) -> Operation<'a, usize>;
}

/// Private Host handoff for trusted deployment adapters. All operations
/// verify the exact grant and continuing applicable policy before revealing
/// state or affecting the request. A process-local proof is not a session.
pub trait InstallationSnapshots: Send + Sync {
    /// Accept one request for the registered installation, not a selected
    /// subset of owners. Retry only the same key and return current verified
    /// status; do not take a second cut if the first outcome is ambiguous.
    ///
    /// # Errors
    /// Refuse unauthorized requests, different history, conflicting reuse or
    /// unverifiable prior acceptance.
    fn request<'a>(
        &'a self,
        grant: &'a Grant<HandoffScope>,
        key: SnapshotKey,
    ) -> Operation<'a, Status>;

    /// Read durable progress. Only a complete, committed set whose protection
    /// is still established can be described as ready after restart.
    ///
    /// # Errors
    /// Refuse unauthorized, unknown, unavailable or uncertain state.
    fn status<'a>(
        &'a self,
        grant: &'a Grant<HandoffScope>,
        key: SnapshotKey,
    ) -> Operation<'a, Status>;

    /// Open exactly one listed artifact of a ready snapshot. Verify its
    /// protection as part of admission to copy, ordered against release.
    ///
    /// # Errors
    /// Refuse unauthorized, unlisted, unavailable, unreconciled or no longer
    /// readable artifacts, without substituting another version.
    fn open<'a>(
        &'a self,
        grant: &'a Grant<HandoffScope>,
        key: SnapshotKey,
        artifact: Artifact,
    ) -> Operation<'a, Box<dyn SnapshotBytes>>;

    /// Explicitly release this snapshot (including a failed or partial one).
    /// A success acknowledges durable completion, including an identical
    /// retry. Fence new readers and late readiness before dropping protection.
    ///
    /// # Errors
    /// Refuse unauthorized, unknown or divergent requests; report unfinished
    /// or unverifiable release without inferring success from missing bytes.
    fn release<'a>(&'a self, grant: &'a Grant<HandoffScope>, key: SnapshotKey)
    -> Operation<'a, ()>;
}

/// One registered data owner's participation; not a port to its live
/// database. Only the Host coordinator can invoke it.
pub trait SnapshotOwner: Send + Sync {
    /// Produce the private consistent image and its committed reference
    /// inventory from the same coordinated view. Retry reconciles the same
    /// cut; no independent or later export can complete this key.
    ///
    /// # Errors
    /// Refuse unauthorized, interrupted, unavailable or inconsistent capture.
    fn capture<'a>(
        &'a self,
        grant: &'a Grant<OwnerScope>,
        key: SnapshotKey,
    ) -> Operation<'a, OwnerCapture>;

    /// Open exactly the immutable image retained for this snapshot and
    /// protect it through completion of the read.
    ///
    /// # Errors
    /// Refuse unauthorized, unlisted, unavailable or unverified images.
    fn open_image<'a>(
        &'a self,
        grant: &'a Grant<OwnerScope>,
        key: SnapshotKey,
        image: OwnerImage,
    ) -> Operation<'a, Box<dyn SnapshotBytes>>;

    /// Fence and relinquish only this snapshot's staged images, even after
    /// partial capture. Keep live data and other snapshots untouched.
    ///
    /// # Errors
    /// Refuse unauthorized or divergent requests; report uncertain cleanup
    /// until the exact release is durably reconciled.
    fn release<'a>(&'a self, grant: &'a Grant<OwnerScope>, key: SnapshotKey) -> Operation<'a, ()>;
}

/// Storage's separate snapshot role, not a cross-owner extension to
/// `ManagedObjects`. Storage also captures its registry as a `SnapshotOwner`.
pub trait SnapshotStorage: Send + Sync {
    /// Protect the exact selected versions before the capture-side protection
    /// ends. Bind a readable immutable backend version or verified staged copy.
    /// An exact retry finds the same pins; a changed selection conflicts.
    ///
    /// # Errors
    /// Refuse unauthorized, missing, unavailable or unverifiable versions. A
    /// partial acquisition cannot yield a complete receipt.
    fn pin<'a>(
        &'a self,
        grant: &'a Grant<StorageScope>,
        request: &'a PinRequest,
    ) -> Operation<'a, StoragePins>;

    /// Open one exact pin, not the ordinary live reference. The release fence
    /// prevents new readers; existing readers still protect their version.
    ///
    /// # Errors
    /// Refuse unauthorized, unlisted or unavailable pins and never substitute.
    fn open_object<'a>(
        &'a self,
        grant: &'a Grant<StorageScope>,
        key: SnapshotKey,
        pin: ObjectPin,
    ) -> Operation<'a, Box<dyn SnapshotBytes>>;

    /// Remove this snapshot's protection only, respecting in-flight readers,
    /// live references, other pins and other reclamation fences.
    ///
    /// # Errors
    /// Refuse unauthorized or divergent requests; report uncertain cleanup
    /// without inferring release from missing metadata after restore.
    fn release<'a>(&'a self, grant: &'a Grant<StorageScope>, key: SnapshotKey)
    -> Operation<'a, ()>;
}
