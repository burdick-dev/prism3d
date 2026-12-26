use std::sync::Arc;

use prism3d_contracts::host::identity_v1::Caller;
use prism3d_contracts::storage::objects_v1::{LocationId, Operation, StorageError};
use prism3d_contracts::storage::warnings_v1::{
    Threshold, WarningSample, WarningSource, WarningState,
};

use super::Capacity;
use crate::registry::store::Limits;
use crate::registry::{Admin, AdminError, LocalRegistry, LocationRevision, destination_error};

/// One editor's change. Neither editor implicitly resets the other setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CapacityEdit {
    /// Clear with `None` to leave only deployment and filesystem constraints.
    QuotaBytes(Option<u64>),
    /// A warning never authorizes a move or changes admission.
    Warning(Threshold),
}

/// Saved settings remain visible during a destination outage.
#[derive(Debug, PartialEq, Eq)]
pub struct CapacitySettings {
    pub revision: LocationRevision,
    pub admin_quota_bytes: Option<u64>,
    pub threshold: Threshold,
    pub capacity: Result<Capacity, StorageError>,
}

impl CapacitySettings {
    /// Evaluate the unrounded admission budget, including disk constraints.
    ///
    /// # Errors
    /// Unconfirmed accounting or a conflicting edit is not a health reading.
    pub fn warning(&self) -> Result<WarningSample, StorageError> {
        let state = match &self.capacity {
            Err(StorageError::Unavailable | StorageError::WrongRoot) => WarningState::Unavailable,
            Err(error) => return Err(*error),
            Ok(capacity) => evaluate(self.threshold, capacity),
        };
        Ok(WarningSample {
            threshold: self.threshold,
            state,
        })
    }

    fn apply(&self, edit: CapacityEdit, deployment: Option<u64>) -> Result<Limits, AdminError> {
        let (quota, threshold) = match edit {
            CapacityEdit::QuotaBytes(quota) => (quota, self.threshold),
            CapacityEdit::Warning(threshold) => (self.admin_quota_bytes, threshold),
        };
        if let CapacityEdit::QuotaBytes(Some(bytes)) = edit
            && (bytes == 0 || deployment.is_some_and(|max| bytes > max))
        {
            return Err(AdminError::InvalidLimit);
        }
        if let Threshold::RemainingPercent(percent) = threshold {
            let limit = Capacity::effective_limit(deployment, quota);
            if !(1..=100).contains(&percent) || !matches!(limit, Some(1..)) {
                return Err(AdminError::InvalidLimit);
            }
        }
        Limits::new(quota, threshold)
    }
}

pub(super) fn evaluate(threshold: Threshold, capacity: &Capacity) -> WarningState {
    let remaining = capacity.available_bytes();
    let low = match threshold {
        Threshold::Off => return WarningState::Disabled,
        Threshold::RemainingBytes(bytes) => remaining <= bytes,
        Threshold::RemainingPercent(percent) => {
            let Some(limit @ 1..) = capacity.quota_bytes else {
                return WarningState::NoLimit;
            };
            u128::from(remaining) * 100 <= u128::from(limit) * u128::from(percent)
        }
    };
    if low {
        WarningState::Low
    } else {
        WarningState::AboveThreshold
    }
}

impl Admin<'_> {
    /// Read one location's saved settings and independently verified capacity.
    ///
    /// # Errors
    /// Refuses unauthorized callers or an unconfirmed registry read.
    pub async fn capacity_settings(
        &self,
        caller: &Caller,
        id: LocationId,
    ) -> Result<CapacitySettings, AdminError> {
        self.authorize(caller).await?;
        let settings = self.registry.capacity_settings(id).await;
        self.authorize(caller).await?;
        Ok(settings?)
    }

    /// Change the observed revision only, preserving existing charges.
    ///
    /// # Errors
    /// Refuses stale, unauthorized, unavailable or invalid edits, including
    /// limits above the deployment ceiling and percentages without a limit.
    pub async fn edit_capacity(
        &self,
        caller: &Caller,
        id: LocationId,
        previous: LocationRevision,
        edit: CapacityEdit,
    ) -> Result<LocationRevision, AdminError> {
        let settings = self.capacity_settings(caller, id).await?;
        if settings.revision != previous {
            return Err(AdminError::Conflict);
        }
        // A concurrent edit can invalidate either the caller's precondition
        // or the capacity read between loading the binding and sampling usage.
        let capacity = match &settings.capacity {
            Ok(capacity) => capacity,
            Err(StorageError::Conflict) => return Err(AdminError::Conflict),
            Err(error) => return Err((*error).into()),
        };
        let limits = settings.apply(edit, capacity.deployment_limit_bytes)?;
        Ok(self
            .registry
            .store
            .save_limits(id, previous, limits)
            .await?)
    }
}

impl LocalRegistry {
    pub(in crate::registry) async fn capacity_settings(
        &self,
        id: LocationId,
    ) -> Result<CapacitySettings, StorageError> {
        let binding = self.store.binding(id).await.map_err(destination_error)?;
        if binding.bucket_binding.is_some() && !binding.bucket_ready {
            return Err(StorageError::Conflict);
        }
        Ok(CapacitySettings {
            revision: LocationRevision(binding.revision),
            admin_quota_bytes: binding.limits.quota()?,
            threshold: binding.limits.threshold()?,
            capacity: self.capacity_for(&binding).await,
        })
    }

    /// Give the release's notification worker only the warning read capability.
    #[must_use]
    pub fn warning_source(self: &Arc<Self>) -> Arc<dyn WarningSource> {
        Arc::new(Warnings(self.clone()))
    }
}

struct Warnings(Arc<LocalRegistry>);

impl WarningSource for Warnings {
    fn destinations(&self) -> Operation<'_, Vec<LocationId>> {
        Box::pin(async {
            let locations = self
                .0
                .store
                .enrolled_locations()
                .await
                .map_err(destination_error)?;
            Ok(locations.into_iter().map(|location| location.id).collect())
        })
    }

    fn sample(&self, id: LocationId) -> Operation<'_, WarningSample> {
        Box::pin(async move { self.0.capacity_settings(id).await?.warning() })
    }
}
