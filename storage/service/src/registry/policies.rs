//! Admins define policies. Only an owner can assign one to its own records.

use prism3d_contracts::host::identity_v1::Caller;
use uuid::Uuid;

use super::{Admin, AdminError, LocationId, PlacementPolicy, name_for_edit};

/// Stable identity and opaque edit precondition for a named policy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PolicyVersion {
    pub id: Uuid,
    pub revision: Uuid,
}

impl PolicyVersion {
    /// Match revisions of one policy across edits, including renames.
    /// Use full equality, not this identity check, for approval.
    #[must_use]
    pub fn same_policy(self, other: Self) -> bool {
        self.id == other.id
    }
}

/// Public catalog metadata, without the identities of any consumers.
#[derive(Debug, PartialEq, Eq)]
pub struct SavedPolicy {
    pub version: PolicyVersion,
    pub name: String,
    pub placement: PlacementPolicy,
}

/// A stable key chosen by an owner, scoped to that owner's grant. The
/// membership of a collection or capture profile stays in the owner database.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PolicySubject(pub Uuid);

/// An owner's selection of one exact policy revision. Never a move permit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PolicyAssignment {
    pub subject: PolicySubject,
    pub policy: PolicyVersion,
    /// Persist this with the version in the owner journal. Storage always
    /// checks the complete assignment under the owner's grant on use.
    pub revision: Uuid,
}

impl Admin<'_> {
    /// List named policies without inspecting any owner's assignments.
    ///
    /// # Errors
    /// Refuses unauthorized callers and unconfirmed catalog reads.
    pub async fn policies(&self, caller: &Caller) -> Result<Vec<SavedPolicy>, AdminError> {
        self.authorize(caller).await?;
        let policies = self.registry.store.policies().await?;
        self.authorize(caller).await?;
        Ok(policies)
    }

    /// Create a policy with `None`, or replace exactly the observed version.
    /// Edits invalidate prior approvals rather than retargeting their subjects.
    ///
    /// # Errors
    /// Refuses unauthorized callers, invalid or duplicate names, stale edits,
    /// unregistered tiers, self-transitions and unrepresentable thresholds.
    pub async fn save_policy(
        &self,
        caller: &Caller,
        previous: Option<PolicyVersion>,
        name: &str,
        placement: PlacementPolicy,
    ) -> Result<SavedPolicy, AdminError> {
        self.authorize(caller).await?;
        let name = name_for_edit(name)?.to_owned();
        self.require_enrolled(placement.initial).await?;
        if let Some(rule) = placement.transition {
            if rule.destination == placement.initial {
                return Err(AdminError::Conflict);
            }
            self.require_enrolled(rule.destination).await?;
        }
        let saved = SavedPolicy {
            version: PolicyVersion {
                id: previous.map_or_else(Uuid::new_v4, |version| version.id),
                revision: Uuid::new_v4(),
            },
            name,
            placement,
        };
        self.registry.store.save_policy(&saved, previous).await?;
        Ok(saved)
    }

    async fn require_enrolled(&self, location: LocationId) -> Result<(), AdminError> {
        let binding = self.registry.store.binding(location).await?;
        if binding.bucket_binding.is_some() && !binding.bucket_ready {
            return Err(AdminError::Conflict);
        }
        Ok(())
    }

    /// Remove an unassigned policy without removing either location.
    ///
    /// # Errors
    /// Refuses unauthorized callers, stale versions and policies still assigned
    /// by any owner, including owners that are currently offline.
    pub async fn remove_policy(
        &self,
        caller: &Caller,
        version: PolicyVersion,
    ) -> Result<(), AdminError> {
        self.authorize(caller).await?;
        Ok(self.registry.store.remove_policy(version).await?)
    }
}
