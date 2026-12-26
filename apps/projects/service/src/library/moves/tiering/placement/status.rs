use std::collections::{BTreeMap, BTreeSet};

use futures_util::{StreamExt, stream};
use prism3d_storage::registry::{TierTransition, TierTrigger};

use super::super::ProjectTierStep;
use super::{
    ApiError, Placement, PolicyAssignment, SavedPolicy, Serialize, StorageError, Uuid, refusal,
};

#[derive(Serialize)]
pub(super) struct Status {
    location_revision: Uuid,
    current: Place,
    policies: Vec<Policy>,
    assignment: Option<Assignment>,
    receipt: Option<Receipt>,
}

#[derive(Clone, Serialize)]
pub(super) struct Place {
    pub id: Uuid,
    name: String,
    pub available: bool,
    revision: Uuid,
}

#[derive(Serialize)]
pub(super) struct Policy {
    id: Uuid,
    revision: Uuid,
    name: String,
    pub transition: Option<Transition>,
}

#[derive(Serialize)]
pub(super) struct Transition {
    pub destination: Place,
    trigger: Trigger,
    value: String,
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum Trigger {
    AgeNs,
    AvailableBytesAtMost,
}

#[derive(Serialize)]
struct Assignment {
    operation: Uuid,
    policy_id: Uuid,
    policy_revision: Uuid,
}

impl From<PolicyAssignment> for Assignment {
    fn from(a: PolicyAssignment) -> Self {
        Self {
            operation: a.revision,
            policy_id: a.policy.id,
            policy_revision: a.policy.revision,
        }
    }
}

#[derive(Serialize)]
struct Receipt {
    assignment: Assignment,
    policy_name: Option<String>,
    destination: Option<Place>,
    switched: bool,
    blocked_step: Option<ProjectTierStep>,
    stale: bool,
}

pub(super) struct Locations(BTreeMap<Uuid, Place>);

impl Locations {
    pub(super) fn get(&self, id: Uuid) -> Result<Place, StorageError> {
        self.0.get(&id).cloned().ok_or(StorageError::Uncertain)
    }

    pub(super) fn policy(&self, saved: SavedPolicy) -> Result<Policy, StorageError> {
        Ok(Policy {
            id: saved.version.id,
            revision: saved.version.revision,
            name: saved.name,
            transition: saved
                .placement
                .transition
                .map(|rule| self.transition(rule))
                .transpose()?,
        })
    }

    fn transition(&self, rule: TierTransition) -> Result<Transition, StorageError> {
        let (trigger, value) = match rule.trigger {
            TierTrigger::Age(age) => (Trigger::AgeNs, age.as_nanos().to_string()),
            TierTrigger::AvailableBytesAtMost(limit) => {
                (Trigger::AvailableBytesAtMost, limit.to_string())
            }
        };
        Ok(Transition {
            destination: self.get(rule.destination.into())?,
            trigger,
            value,
        })
    }
}

impl Placement {
    // After a switch the original rule is no longer in the picker. Do not
    // label an old approval with the name of a later edit.
    async fn receipt_name(
        &self,
        row: &super::Approval,
        choices: &[SavedPolicy],
    ) -> Result<Option<String>, StorageError> {
        let version = row.assignment().policy;
        if self.source == row.source_id {
            return Ok(choices
                .iter()
                .find(|p| p.version == version)
                .map(|p| p.name.clone()));
        }
        let original = self
            .tiers
            .port
            .policy_choices(&self.tiers.storage.grant, row.source_id.into())
            .await?;
        Ok(original
            .into_iter()
            .find(|p| p.version == version)
            .map(|p| p.name))
    }

    // Probe each relevant tier once, not once per rule. An unavailable
    // binding must not prevent the writer seeing or withdrawing an operation.
    pub(super) async fn locations(
        &self,
        policies: &[SavedPolicy],
    ) -> Result<Locations, StorageError> {
        let mut ids = BTreeSet::from([self.source]);
        ids.extend(
            policies
                .iter()
                .filter_map(|p| p.placement.transition.map(|t| Uuid::from(t.destination))),
        );
        ids.extend(self.receipt.as_ref().and_then(|row| row.destination_id));
        let storage = &self.tiers.storage;
        let enrolled = storage
            .locations()
            .ok_or(StorageError::Unavailable)?
            .enrolled()
            .await
            .map_err(ApiError::storage_cause("read placement destinations"))
            .map_err(refusal)?;
        let places = stream::iter(enrolled.into_iter().filter(|l| ids.contains(&l.id.into())))
            .map(|location| async move {
                let available = self
                    .tiers
                    .port
                    .check_location(&storage.grant, location.id)
                    .await
                    .is_ok();
                let id = location.id.into();
                (
                    id,
                    Place {
                        id,
                        name: location.name,
                        revision: location.revision.into(),
                        available,
                    },
                )
            })
            .buffer_unordered(4)
            .collect()
            .await;
        Ok(Locations(places))
    }

    pub(super) async fn status(&self) -> Result<Status, StorageError> {
        let policies = self.policies().await?;
        let locations = self.locations(&policies).await?;
        let receipt = if let Some(row) = &self.receipt {
            // An admitted copy has already spent some budget. Never charge
            // its full estimate again to decide whether it can resume.
            let stale = if row.switched {
                Some(self.source) != row.destination_id
            } else {
                !policies
                    .iter()
                    .any(|p| p.version == row.assignment().policy)
                    || match self.tiers.selection(row).await {
                        Ok(_) => false,
                        Err(StorageError::Missing | StorageError::Conflict) => true,
                        Err(error) => return Err(error),
                    }
            };
            Some(Receipt {
                assignment: row.assignment().into(),
                policy_name: self.receipt_name(row, &policies).await?,
                destination: row.destination_id.map(|id| locations.get(id)).transpose()?,
                switched: row.switched,
                blocked_step: row.blocked_step,
                stale,
            })
        } else {
            None
        };
        Ok(Status {
            location_revision: self.revision,
            current: locations.get(self.source)?,
            policies: policies
                .into_iter()
                .map(|p| locations.policy(p))
                .collect::<Result<_, _>>()?,
            assignment: self.assignment.map(Into::into),
            receipt,
        })
    }
}
