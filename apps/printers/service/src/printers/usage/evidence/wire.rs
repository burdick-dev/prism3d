use prism3d_contracts::machines::Position;
use prism3d_contracts::machines::usage_v1::{
    Percentages, ReadError, ReportedTag, UsageOutcome, UsageRevision,
};

use super::{Outcome, Payload, Revision};

impl TryFrom<Revision> for UsageRevision {
    type Error = ReadError;

    fn try_from(value: Revision) -> Result<Self, ReadError> {
        use ReadError::InvalidHistory;

        let Payload {
            spot,
            occupant,
            percent,
            grams,
            outcome,
        } = value.payload;
        let serial = occupant.as_ref().and_then(|o| o.serial.as_deref());
        let percentages = percent
            .map(|percent| {
                Ok(Percentages {
                    at_start: percent.start.try_into().map_err(|_| InvalidHistory)?,
                    latest: percent.latest.try_into().map_err(|_| InvalidHistory)?,
                })
            })
            .transpose()?;
        Ok(Self {
            fact_id: value.fact.into(),
            revision: value.revision,
            machine_id: value.machine.into(),
            job_id: value.job.into(),
            position: Position {
                holder: spot
                    .holder
                    .as_str()
                    .try_into()
                    .map_err(|_| InvalidHistory)?,
                unit_serial: serial
                    .map(TryInto::try_into)
                    .transpose()
                    .map_err(|_| InvalidHistory)?,
                slot: spot.slot.try_into().map_err(|_| InvalidHistory)?,
            },
            occupancy_observed_at: occupant.as_ref().and_then(|o| o.at),
            tag: occupant.and_then(|o| o.tag).map(|tag| ReportedTag {
                kind: tag.kind,
                value: tag.value,
            }),
            percentages,
            planned_grams: grams
                .map(TryInto::try_into)
                .transpose()
                .map_err(|_| InvalidHistory)?,
            outcome: match outcome {
                Outcome::InProgress => UsageOutcome::InProgress,
                Outcome::Finished => UsageOutcome::Finished,
                Outcome::EndedWithoutSuccess => UsageOutcome::EndedWithoutSuccess,
            },
        })
    }
}
