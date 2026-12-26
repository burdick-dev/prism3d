use std::time::Duration;

use prism3d_contracts::host::identity_v1::Caller;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{Error, count};
use crate::registry::{
    Admin, PlacementPolicy, PolicyVersion, SavedPolicy, TierTransition, TierTrigger,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PolicyChange {
    #[serde(deserialize_with = "Deserialize::deserialize")]
    id: Option<Uuid>,
    #[serde(deserialize_with = "Deserialize::deserialize")]
    revision: Option<Uuid>,
    name: String,
    initial_id: Uuid,
    #[serde(deserialize_with = "Deserialize::deserialize")]
    transition: Option<Transition>,
}

impl PolicyChange {
    pub(super) async fn save(self, admin: &Admin<'_>, caller: &Caller) -> Result<(), Error> {
        let previous = match (self.id, self.revision) {
            (None, None) => None,
            (Some(id), Some(revision)) => Some(PolicyVersion { id, revision }),
            _ => return Err(Error::Invalid),
        };
        let placement = PlacementPolicy {
            initial: self.initial_id.into(),
            transition: self.transition.map(TryInto::try_into).transpose()?,
        };
        admin
            .save_policy(caller, previous, &self.name, placement)
            .await?;
        Ok(())
    }
}

#[derive(Serialize)]
pub(super) struct Policy {
    id: Uuid,
    revision: Uuid,
    name: String,
    initial_id: Uuid,
    transition: Option<Transition>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Transition {
    destination_id: Uuid,
    trigger: Trigger,
    value: String,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Trigger {
    AgeSeconds,
    AvailableBytes,
}

impl From<SavedPolicy> for Policy {
    fn from(saved: SavedPolicy) -> Self {
        Self {
            id: saved.version.id,
            revision: saved.version.revision,
            name: saved.name,
            initial_id: saved.placement.initial.into(),
            transition: saved.placement.transition.map(Transition::from),
        }
    }
}

impl From<TierTransition> for Transition {
    fn from(rule: TierTransition) -> Self {
        let (trigger, value) = match rule.trigger {
            TierTrigger::Age(age) => {
                let seconds = format!("{}.{:09}", age.as_secs(), age.subsec_nanos());
                (
                    Trigger::AgeSeconds,
                    seconds
                        .trim_end_matches('0')
                        .trim_end_matches('.')
                        .to_owned(),
                )
            }
            TierTrigger::AvailableBytesAtMost(bytes) => {
                (Trigger::AvailableBytes, bytes.to_string())
            }
        };
        Self {
            destination_id: rule.destination.into(),
            trigger,
            value,
        }
    }
}

impl TryFrom<Transition> for TierTransition {
    type Error = Error;

    fn try_from(rule: Transition) -> Result<Self, Error> {
        let trigger = match rule.trigger {
            Trigger::AgeSeconds => TierTrigger::Age(age(&rule.value)?),
            Trigger::AvailableBytes => TierTrigger::AvailableBytesAtMost(count(&rule.value)?),
        };
        Ok(Self {
            destination: rule.destination_id.into(),
            trigger,
        })
    }
}

// A stored policy may have subsecond precision. Never round a rule to an
// earlier eligibility time when only its name is being edited.
fn age(value: &str) -> Result<Duration, Error> {
    let (seconds, nanos) = match value.split_once('.') {
        None => (value, 0),
        Some((whole, fraction)) if (1..=9).contains(&fraction.len()) => {
            let nanos = count(&format!("{fraction:0<9}"))?;
            let Ok(nanos) = u32::try_from(nanos) else {
                return Err(Error::Invalid);
            };
            (whole, nanos)
        }
        Some(_) => return Err(Error::Invalid),
    };
    let age = Duration::new(count(seconds)?, nanos);
    if i64::try_from(age.as_nanos()).is_err() {
        return Err(Error::Invalid);
    }
    Ok(age)
}
