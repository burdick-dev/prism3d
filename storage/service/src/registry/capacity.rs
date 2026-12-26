//! Location quotas count retained charges. Filesystem admission subtracts only
//! space not yet known to be allocated, across all roots on that filesystem.

use std::fs::File;
use std::os::unix::fs::MetadataExt;

use prism3d_contracts::host::identity_v1::Caller;
use prism3d_contracts::storage::objects_v1::{LocationId, StorageError};

use super::store::{Binding, Usage};
use super::writes::{file, uncertain};
use super::{Admin, AdminError, LocalRegistry, destination_error, root};
use crate::RootMarkerId;

mod settings;
pub use settings::{CapacityEdit, CapacitySettings};

#[cfg(test)]
mod tests;

pub(super) const HEADROOM: u64 = 64 * 1024 * 1024;
pub(super) const MIN_CHARGE: i64 = 4096;

/// A point-in-time admission estimate, not an allocation or a deletion permit.
#[derive(Debug, PartialEq, Eq)]
pub struct Capacity {
    /// Upper bound supplied by the deployment, if any.
    pub deployment_limit_bytes: Option<u64>,
    /// Effective limit for this destination, independent of filesystem space.
    pub quota_bytes: Option<u64>,
    /// All managed write charges here, including pending and retained bytes.
    pub charged_bytes: u64,
    /// Portion of the charge without a confirmed complete stage.
    pub pending_bytes: u64,
    /// Buckets have a deployment limit but do not report free space.
    pub local: Option<LocalSpace>,
}

/// Space observed on the selected local filesystem.
#[derive(Debug, PartialEq, Eq)]
pub struct LocalSpace {
    pub free_bytes: u64,
    pub headroom_bytes: u64,
    /// Includes other roots on this volume and unverified pending peers.
    pub volume_pending_bytes: u64,
}

impl LocalSpace {
    fn include_peer(&mut self, device: u64, peer: Result<u64, StorageError>, bytes: u64) {
        // A missing or unverified peer is not evidence of a separate volume.
        match peer {
            Ok(other) if device != other => return,
            Err(error) => {
                tracing::warn!(%error, "counting unverified pending Storage peer against local space")
            }
            Ok(_) => {}
        }
        self.volume_pending_bytes = self.volume_pending_bytes.saturating_add(bytes);
    }

    fn available(&self) -> u64 {
        self.free_bytes
            .saturating_sub(self.headroom_bytes)
            .saturating_sub(self.volume_pending_bytes)
    }
}

impl Capacity {
    fn effective_limit(deployment: Option<u64>, quota: Option<u64>) -> Option<u64> {
        deployment.into_iter().chain(quota).min()
    }

    /// Remaining budget for new charges. Even an empty object needs 4 KiB.
    #[must_use]
    pub fn available_bytes(&self) -> u64 {
        let remaining = self
            .quota_bytes
            .unwrap_or(i64::MAX.unsigned_abs())
            .saturating_sub(self.charged_bytes);
        self.local
            .as_ref()
            .map_or(remaining, |space| remaining.min(space.available()))
    }
}

pub(super) struct Budget {
    pub limit: i64,
    pub local: Option<LocalSample>,
}

pub(super) struct LocalSample {
    pub revision: i64,
    pub available: i64,
}

impl LocalRegistry {
    /// Set a managed-object quota on a trusted local root at composition time.
    /// A lower limit blocks new charges without revoking existing reservations.
    ///
    /// # Errors
    /// Rejects unknown root keys and limits outside the accounting range.
    pub fn with_local_quota(mut self, key: &str, bytes: u64) -> Result<Self, StorageError> {
        if !self.roots.contains_key(key) {
            return Err(StorageError::Missing);
        }
        let Ok(limit) = i64::try_from(bytes) else {
            return Err(StorageError::Capacity);
        };
        self.local_quotas.insert(key.to_owned(), limit);
        Ok(self)
    }

    pub(super) async fn budget(&self, id: LocationId, bytes: u64) -> Result<Budget, StorageError> {
        let binding = self.store.binding(id).await.map_err(destination_error)?;
        if binding.bucket_binding.is_some() {
            let limit = self.bucket_limit(&binding).await?;
            crate::s3::checked_put_length(bytes)?;
            return Ok(Budget { limit, local: None });
        }
        let (usage, space) = self.local_space(&binding).await?;
        Ok(Budget {
            limit: self
                .local_quotas
                .get(&binding.root_key)
                .copied()
                .unwrap_or(i64::MAX),
            local: Some(LocalSample {
                revision: usage.admission_revision,
                available: i64::try_from(space.available()).map_err(uncertain)?,
            }),
        })
    }

    async fn bucket_limit(&self, binding: &Binding) -> Result<i64, StorageError> {
        let deployment = self.s3.as_ref().ok_or(StorageError::Unavailable)?;
        Ok(deployment.open(binding).await?.maximum)
    }

    async fn local_space(&self, binding: &Binding) -> Result<(Usage, LocalSpace), StorageError> {
        let target = self.open_local(binding).await.map_err(destination_error)?;
        // Snapshot pending writes *before* sampling free space. A stage that
        // leaves the pending set has already synced the file and directory.
        let mut rows = self.store.usage(binding.id.into(), true).await?;
        let index = rows
            .iter()
            .position(|row| row.id == binding.id)
            .ok_or(StorageError::Missing)?;
        let usage = rows.swap_remove(index);
        let (device, free_bytes) =
            file::blocking(move || Ok((volume(&target)?, file::free_bytes(&target)?))).await?;
        let mut space = LocalSpace {
            free_bytes,
            headroom_bytes: HEADROOM,
            volume_pending_bytes: u64::try_from(usage.pending_bytes).map_err(uncertain)?,
        };
        for peer in rows {
            // Never persist device numbers across mount changes or reboots.
            space.include_peer(
                device,
                self.peer_volume(&peer).await,
                u64::try_from(peer.pending_bytes).map_err(uncertain)?,
            );
        }
        Ok((usage, space))
    }

    async fn peer_volume(&self, peer: &Usage) -> Result<u64, StorageError> {
        let path = self.path(&peer.root_key).map_err(destination_error)?;
        let root = root::open(path, RootMarkerId(peer.marker))
            .await
            .map_err(destination_error)?;
        file::blocking(move || volume(&root)).await
    }
}

fn volume(root: &File) -> Result<u64, StorageError> {
    Ok(root.metadata().map_err(uncertain)?.dev())
}

impl LocalRegistry {
    /// One calculation for Admin reporting and non-reserving tier previews.
    pub(super) async fn capacity_for(&self, binding: &Binding) -> Result<Capacity, StorageError> {
        let (usage, quota, local) = if binding.bucket_binding.is_some() {
            let limit = self.bucket_limit(binding).await?;
            let usage = self
                .store
                .usage(binding.id.into(), false)
                .await?
                .pop()
                .ok_or(StorageError::Missing)?;
            (usage, Some(limit), None)
        } else {
            let (usage, space) = self.local_space(binding).await?;
            (
                usage,
                self.local_quotas.get(&binding.root_key).copied(),
                Some(space),
            )
        };
        // Do not pair a newer usage sample with stale credentials or limits.
        if usage.location_revision != binding.revision {
            return Err(StorageError::Conflict);
        }
        let deployment_limit_bytes = quota.map(u64::try_from).transpose().map_err(uncertain)?;
        let admin_quota = binding.limits.quota()?;
        Ok(Capacity {
            deployment_limit_bytes,
            quota_bytes: Capacity::effective_limit(deployment_limit_bytes, admin_quota),
            charged_bytes: u64::try_from(usage.charged_bytes).map_err(uncertain)?,
            pending_bytes: u64::try_from(usage.pending_bytes).map_err(uncertain)?,
            local,
        })
    }
}

impl Admin<'_> {
    /// Probe an enrolled destination without disclosing paths or object records.
    ///
    /// # Errors
    /// Refuses unauthorized callers, unavailable or mismatched destinations
    /// and unconfirmed accounting. Unknown free space never grants capacity.
    pub async fn capacity(&self, caller: &Caller, id: LocationId) -> Result<Capacity, AdminError> {
        self.authorize(caller).await?;
        let binding = self.registry.store.binding(id).await?;
        let capacity = self.registry.capacity_for(&binding).await?;
        self.authorize(caller).await?;
        Ok(capacity)
    }
}
