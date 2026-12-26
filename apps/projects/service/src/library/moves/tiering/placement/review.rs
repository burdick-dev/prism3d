use std::time::SystemTime;

use chrono::{DateTime, Utc};
use prism3d_storage::registry::{TierPreview, TierUnit};
use sha2::{Digest, Sha256};

use super::super::select;
use super::status::{Place, Policy};
use super::{
    ApiError, Choice, Placement, PolicyVersion, Serialize, StorageError, Uuid, database, refusal,
};

#[derive(Serialize)]
pub(super) struct Assessment {
    current: Place,
    rule: Policy,
    latest_save: String,
    impact: Impact,
    pub review: Option<String>,
    #[serde(skip)]
    pub fingerprint: [u8; 32],
    #[serde(skip)]
    pub policy: PolicyVersion,
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Impact {
    Stay,
    WouldMove {
        versions: usize,
        charge_bytes: String,
    },
    Blocked {
        location_id: Uuid,
        reason: Reason,
    },
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum Reason {
    Capacity,
    Unavailable,
    Unverified,
    Changed,
}

impl From<StorageError> for Reason {
    fn from(reason: StorageError) -> Self {
        match reason {
            StorageError::Capacity => Self::Capacity,
            StorageError::Conflict => Self::Changed,
            StorageError::Unverified | StorageError::WrongRoot | StorageError::InvalidRange => {
                Self::Unverified
            }
            StorageError::Unavailable
            | StorageError::Missing
            | StorageError::Uncertain
            | StorageError::Forbidden => Self::Unavailable,
        }
    }
}

impl Impact {
    fn from_preview(preview: TierPreview, source: &Place, rule: &Policy) -> Self {
        match preview {
            TierPreview::WouldMove {
                versions,
                charge_bytes,
                ..
            } => Self::WouldMove {
                versions,
                charge_bytes: charge_bytes.to_string(),
            },
            TierPreview::Blocked { location, reason } => Self::Blocked {
                location_id: location.into(),
                reason: reason.into(),
            },
            // Stay can short-circuit Storage's capacity and identity checks.
            TierPreview::Stay => std::iter::once(source)
                .chain(rule.transition.as_ref().map(|t| &t.destination))
                .find(|place| !place.available)
                .map_or(Self::Stay, |place| Self::Blocked {
                    location_id: place.id,
                    reason: Reason::Unavailable,
                }),
        }
    }
}

impl Placement {
    pub(super) async fn assess(&self, choice: &Choice) -> Result<Assessment, StorageError> {
        if choice.location_revision != self.revision
            || choice.previous != self.assignment.map(|a| a.revision)
            || (self.assignment.is_none() && self.receipt.is_some())
        {
            return Err(StorageError::Conflict);
        }
        let policy = PolicyVersion {
            id: choice.policy_id,
            revision: choice.policy_revision,
        };
        let saved = self
            .policies()
            .await?
            .into_iter()
            .find(|p| p.version == policy)
            .ok_or(StorageError::Conflict)?;
        let selection = {
            let mut tx = self.tiers.state.pool.read().await.map_err(database)?;
            select(
                &mut tx,
                &self.tiers.storage,
                self.writer.project,
                self.source,
                false,
            )
            .await?
        };
        let locations = self.locations(std::slice::from_ref(&saved)).await?;
        let unit = TierUnit::Collection {
            references: &selection.references,
            eligible_since: selection.eligible_since,
        };
        let preview = self
            .tiers
            .port
            .preview_tiering(
                &self.tiers.storage.grant,
                saved.placement,
                unit,
                SystemTime::now(),
            )
            .await
            // Failure to establish the collection's live source is not
            // loss of project membership. Report it without leaking object IDs.
            .unwrap_or_else(|reason| TierPreview::Blocked {
                location: saved.placement.initial,
                reason,
            });
        let current = locations.get(self.source)?;
        let rule = locations.policy(saved)?;
        let impact = Impact::from_preview(preview, &current, &rule);
        let latest_save = DateTime::<Utc>::from(selection.eligible_since).to_rfc3339();
        let mut assessment = Assessment {
            current,
            rule,
            impact,
            latest_save,
            review: None,
            policy,
            fingerprint: selection.fingerprint,
        };
        if !matches!(assessment.impact, Impact::Blocked { .. }) {
            // This is a comparison token, not a capability. Bind what the
            // writer saw to the private selection without exposing its rows.
            let summary = serde_json::to_vec(&(self.writer.profile, choice, &assessment))
                .map_err(ApiError::internal_cause("serialize placement review"))
                .map_err(refusal)?;
            let hash = Sha256::new()
                .chain_update(selection.fingerprint)
                .chain_update(summary);
            assessment.review = Some(hex::encode(hash.finalize()));
        }
        Ok(assessment)
    }
}
