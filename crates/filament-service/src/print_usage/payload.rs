use std::num::{NonZeroU32, NonZeroU64};

use chrono::{DateTime, Utc};
use prism3d_contracts::machines::usage_v1::{
    Percentages, ReportedTag, UsageOutcome, UsageRevision,
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::machines::CatchUpError;

#[derive(Serialize, Deserialize)]
pub(super) struct Payload {
    revision: NonZeroU64,
    machine: Uuid,
    serial: Option<String>,
    at: Option<DateTime<Utc>>,
    tag: Option<(String, String)>,
    percentages: Option<(f64, f64)>,
    planned: Option<f64>,
    outcome: Outcome,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Outcome {
    InProgress,
    Finished,
    EndedWithoutSuccess,
}

impl From<&UsageRevision> for Payload {
    fn from(fact: &UsageRevision) -> Self {
        Self {
            revision: fact.revision,
            machine: fact.machine_id.into(),
            serial: fact
                .position
                .unit_serial
                .as_ref()
                .map(|serial| serial.as_ref().to_owned()),
            at: fact.occupancy_observed_at,
            tag: fact
                .tag
                .as_ref()
                .map(|tag| (tag.kind.clone(), tag.value.clone())),
            percentages: fact
                .percentages
                .map(|p| (p.at_start.into(), p.latest.into())),
            planned: fact.planned_grams.map(Into::into),
            outcome: match fact.outcome {
                UsageOutcome::InProgress => Outcome::InProgress,
                UsageOutcome::Finished => Outcome::Finished,
                UsageOutcome::EndedWithoutSuccess => Outcome::EndedWithoutSuccess,
            },
        }
    }
}

impl Payload {
    pub(super) fn decode(
        &self,
        fact: Uuid,
        job: Uuid,
        holder: &str,
        position: i32,
    ) -> Result<UsageRevision, CatchUpError> {
        Ok(UsageRevision {
            fact_id: fact.into(),
            revision: self.revision,
            machine_id: self.machine.into(),
            job_id: job.into(),
            position: prism3d_contracts::machines::Position {
                holder: holder.try_into().map_err(|_| CatchUpError::Conflict)?,
                unit_serial: self
                    .serial
                    .as_deref()
                    .map(TryInto::try_into)
                    .transpose()
                    .map_err(|_| CatchUpError::Conflict)?,
                slot: u32::try_from(position)
                    .ok()
                    .and_then(NonZeroU32::new)
                    .ok_or(CatchUpError::Conflict)?,
            },
            occupancy_observed_at: self.at,
            tag: self.tag.as_ref().map(|(kind, value)| ReportedTag {
                kind: kind.clone(),
                value: value.clone(),
            }),
            percentages: self
                .percentages
                .map(|(start, latest)| {
                    Ok::<_, CatchUpError>(Percentages {
                        at_start: start.try_into().map_err(|_| CatchUpError::Conflict)?,
                        latest: latest.try_into().map_err(|_| CatchUpError::Conflict)?,
                    })
                })
                .transpose()?,
            planned_grams: self
                .planned
                .map(TryInto::try_into)
                .transpose()
                .map_err(|_| CatchUpError::Conflict)?,
            outcome: match self.outcome {
                Outcome::InProgress => UsageOutcome::InProgress,
                Outcome::Finished => UsageOutcome::Finished,
                Outcome::EndedWithoutSuccess => UsageOutcome::EndedWithoutSuccess,
            },
        })
    }
}
