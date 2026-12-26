use std::ops::Deref;
use std::time::SystemTime;

use prism3d_contracts::storage::objects_v1::{LocationId, OwnerGrant, StorageError};
use uuid::Uuid;

use super::{LocalObjects, TierPreview, TierUnit};
use crate::registry::{
    LocalRegistry, PlacementPolicy, PolicyAssignment, PolicySubject, PolicyVersion, SavedPolicy,
};

impl<R: Deref<Target = LocalRegistry>> LocalObjects<R> {
    /// Named rules applicable at one source. The owner must verify write
    /// access to its collection before offering these choices to a person.
    ///
    /// # Errors
    /// Refuses foreign grants and unconfirmed catalog reads.
    pub async fn policy_choices(
        &self,
        grant: &OwnerGrant,
        source: LocationId,
    ) -> Result<Vec<SavedPolicy>, StorageError> {
        self.access.authorize(grant)?;
        self.registry.store.choices(Some(source.into())).await
    }

    /// Read this owner's last selection, even if an edit has since made it
    /// stale. Use `resolve_policy` to check it before using the rule.
    ///
    /// # Errors
    /// Refuses foreign grants and unconfirmed catalog reads.
    pub async fn policy_assignment(
        &self,
        grant: &OwnerGrant,
        subject: PolicySubject,
    ) -> Result<Option<PolicyAssignment>, StorageError> {
        let owner = self.access.authorize(grant)?;
        self.registry.store.assignment(owner, subject).await
    }

    /// Accept an exact policy version for a subject. Supply `None` only for
    /// an unassigned subject. A lost reply can be reconciled by reading it.
    ///
    /// # Errors
    /// Refuses foreign grants, a mismatched subject, concurrent assignments
    /// and policies that have changed since selection.
    pub async fn assign_policy(
        &self,
        grant: &OwnerGrant,
        subject: PolicySubject,
        previous: Option<PolicyAssignment>,
        policy: PolicyVersion,
    ) -> Result<PolicyAssignment, StorageError> {
        let owner = self.access.authorize(grant)?;
        if previous.is_some_and(|prior| prior.subject != subject) {
            return Err(StorageError::Conflict);
        }
        let assignment = PolicyAssignment {
            subject,
            policy,
            revision: Uuid::new_v4(),
        };
        self.registry
            .store
            .assign(owner, assignment, previous)
            .await?;
        Ok(assignment)
    }

    /// Resolve a still-current assignment for allocation or preview. This
    /// point-in-time check is not authority to switch existing data.
    ///
    /// # Errors
    /// Refuses foreign grants, withdrawn selections and stale policy revisions.
    pub async fn resolve_policy(
        &self,
        grant: &OwnerGrant,
        assignment: PolicyAssignment,
    ) -> Result<PlacementPolicy, StorageError> {
        let owner = self.access.authorize(grant)?;
        self.registry.store.resolve_policy(owner, assignment).await
    }

    /// Hold the exact assignment and policy revision through the owner's
    /// final metadata commit. Acquire only after all object I/O and verification.
    /// Drop immediately after commit or cancellation; SQLite excludes all
    /// Storage writers while held. This does not authorize the owner-side move.
    ///
    /// # Errors
    /// Refuses foreign grants, stale or withdrawn assignments, changed policies
    /// and unconfirmed catalog reads.
    pub async fn hold_assignment(
        &self,
        grant: &OwnerGrant,
        assignment: PolicyAssignment,
    ) -> Result<impl Send + 'static + use<R>, StorageError> {
        let owner = self.access.authorize(grant)?;
        self.registry.store.hold_assignment(owner, assignment).await
    }

    /// Preview an owner's saved selection. Recheck both revisions after
    /// probing the tiers so a concurrent edit cannot silently retarget it.
    ///
    /// # Errors
    /// Refuses stale assignments and propagates owner and preview failures.
    pub async fn preview_assignment(
        &self,
        grant: &OwnerGrant,
        assignment: PolicyAssignment,
        unit: TierUnit<'_>,
        now: SystemTime,
    ) -> Result<TierPreview, StorageError> {
        let policy = self.resolve_policy(grant, assignment).await?;
        let preview = self.preview_tiering(grant, policy, unit, now).await?;
        self.resolve_policy(grant, assignment).await?;
        Ok(preview)
    }

    /// Withdraw exactly the owner's observed selection, including a stale one.
    ///
    /// # Errors
    /// Refuses foreign grants or an assignment that was replaced or withdrawn.
    pub async fn unassign_policy(
        &self,
        grant: &OwnerGrant,
        assignment: PolicyAssignment,
    ) -> Result<(), StorageError> {
        let owner = self.access.authorize(grant)?;
        self.registry.store.unassign(owner, assignment).await
    }
}
