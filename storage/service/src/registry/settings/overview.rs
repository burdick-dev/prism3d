use std::collections::BTreeSet;
use std::time::Duration;

use futures_util::{StreamExt, TryStreamExt, stream};
use prism3d_contracts::host::identity_v1::Caller;
use prism3d_contracts::storage::objects_v1::StorageError;
use prism3d_contracts::storage::warnings_v1::WarningState;
use serde::Serialize;
use uuid::Uuid;

use super::policy::Policy;
use super::{Error, Suggestion, Warning};
use crate::registry::store::CatalogEntry;
use crate::registry::{Admin, AdminError, Capacity, CapacitySettings, LocalRegistry};

/// Non-secret view for the authenticated Admin. The owner can further restrict
/// removal based on its own bindings without returning the underlying records.
#[derive(Serialize)]
pub struct Overview {
    suggestion: Option<Suggestion>,
    roots: BTreeSet<String>,
    can_add_s3: bool,
    locations: Vec<Destination>,
    policies: Vec<Policy>,
}

impl Overview {
    /// Keep the release's initial destination and any owner-bound locations.
    pub fn protect(&mut self, bound: impl Fn(Uuid) -> bool) {
        for location in &mut self.locations {
            location.removable &= !bound(location.id);
        }
    }
}

#[derive(Serialize)]
struct Destination {
    id: Uuid,
    name: String,
    revision: Uuid,
    kind: &'static str,
    removable: bool,
    health: &'static str,
    capacity: Option<Budget>,
}

#[derive(Serialize)]
struct Budget {
    charged_bytes: String,
    pending_bytes: String,
    available_bytes: String,
    free_bytes: Option<String>,
    quota_bytes: Option<String>,
    admin_quota_bytes: Option<String>,
    deployment_limit_bytes: Option<String>,
    warning: Warning,
    low: Option<bool>,
}

impl Budget {
    fn measured(report: &CapacitySettings, capacity: &Capacity) -> Result<Self, Error> {
        let Ok(sample) = report.warning() else {
            return Err(Error::Unavailable);
        };
        let low = match sample.state {
            WarningState::Low => Some(true),
            WarningState::AboveThreshold | WarningState::Disabled => Some(false),
            WarningState::NoLimit | WarningState::Unavailable => None,
        };
        Ok(Self {
            charged_bytes: capacity.charged_bytes.to_string(),
            pending_bytes: capacity.pending_bytes.to_string(),
            available_bytes: capacity.available_bytes().to_string(),
            free_bytes: capacity
                .local
                .as_ref()
                .map(|space| space.free_bytes.to_string()),
            quota_bytes: capacity.quota_bytes.map(|bytes| bytes.to_string()),
            admin_quota_bytes: report.admin_quota_bytes.map(|bytes| bytes.to_string()),
            deployment_limit_bytes: capacity
                .deployment_limit_bytes
                .map(|bytes| bytes.to_string()),
            warning: sample.threshold.into(),
            low,
        })
    }
}

pub(super) fn safe_key(name: &str) -> bool {
    (1..=80).contains(&name.chars().count())
        && name == name.trim()
        && !name
            .chars()
            .any(|c| c.is_control() || matches!(c, '/' | '\\'))
}

pub(super) async fn load(admin: &Admin<'_>, caller: &Caller) -> Result<Overview, Error> {
    admin.authorize(caller).await?;
    let registry = admin.registry;
    let entries = registry.store.catalog().await?;
    let mut roots: BTreeSet<_> = registry
        .roots
        .keys()
        .filter(|key| safe_key(key))
        .cloned()
        .collect();
    for entry in &entries {
        roots.remove(&entry.root_key);
    }
    // Verify the caller on both sides of the complete read, not once per
    // destination: ingress verification can involve an external identity provider.
    let policies = registry.store.policies().await.map_err(AdminError::from)?;
    let mut used: BTreeSet<Uuid> = policies
        .iter()
        .flat_map(|policy| {
            let rule = policy.placement;
            [Some(rule.initial), rule.transition.map(|t| t.destination)]
                .into_iter()
                .flatten()
                .map(Uuid::from)
        })
        .collect();
    // Bound parallel disk and remote probes while retaining the catalog order.
    let suggestion = registry.store.suggestion().await?;
    used.extend(suggestion.as_ref().map(|current| current.id));
    let mut overview = Overview {
        suggestion,
        roots,
        can_add_s3: registry.s3.is_some(),
        locations: stream::iter(entries)
            .map(|entry| destination(registry, entry))
            .buffered(4)
            .try_collect()
            .await?,
        policies: policies.into_iter().map(Policy::from).collect(),
    };
    overview.protect(|id| used.contains(&id));
    admin.authorize(caller).await?;
    Ok(overview)
}

async fn destination(registry: &LocalRegistry, entry: CatalogEntry) -> Result<Destination, Error> {
    let kind = if entry.bucket {
        "s3"
    } else if entry.initial {
        "local"
    } else {
        "mount"
    };
    let mut item = Destination {
        id: entry.id,
        name: entry.name,
        revision: entry.revision,
        kind,
        removable: false,
        health: "unavailable",
        capacity: None,
    };
    // A single slow mount must not hide the rest of the workshop.
    let probe = registry.capacity_settings(entry.id.into());
    let Ok(result) = tokio::time::timeout(Duration::from_secs(3), probe).await else {
        return Ok(item);
    };
    let report = result.map_err(AdminError::from)?;
    if Uuid::from(report.revision) != entry.revision {
        return Err(Error::Conflict);
    }
    match &report.capacity {
        Ok(capacity) => {
            item.health = "available";
            item.removable = !entry.initial && !entry.retained;
            item.capacity = Some(Budget::measured(&report, capacity)?);
        }
        Err(StorageError::WrongRoot) => item.health = "wrong_root",
        Err(StorageError::Unavailable) => {}
        Err(StorageError::Conflict | StorageError::Missing) => return Err(Error::Conflict),
        Err(StorageError::Forbidden) => return Err(Error::Forbidden),
        Err(
            StorageError::Uncertain
            | StorageError::Unverified
            | StorageError::InvalidRange
            | StorageError::Capacity,
        ) => item.health = "unknown",
    }
    Ok(item)
}
