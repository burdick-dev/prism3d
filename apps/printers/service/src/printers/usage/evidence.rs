use std::num::NonZeroU64;

use chrono::{DateTime, Utc};
use prism3d_contracts::machines::materials_v1::JobProgress;
use prism3d_contracts::machines::usage_v1::{PlannedGrams, RemainingPercent};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{OccupancyStamps, Subject};
use crate::printers::status::{Feed, Position, PrinterStatus, SlotTag};

mod wire;

#[derive(Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Outcome {
    #[default]
    InProgress,
    Finished,
    EndedWithoutSuccess,
}

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
pub(super) struct State {
    pub outcome: Outcome,
    pub progress: Option<f64>,
    slots: Vec<SlotUsage>,
}

impl State {
    pub(super) fn observe(&mut self, update: &PrinterStatus, opening: Option<&OccupancyStamps>) {
        if let Some(progress) = update.job_progress {
            match JobProgress::try_from(progress) {
                Ok(progress) => self.progress = Some(progress.into()),
                Err(_) => tracing::debug!("printer returned out-of-range usage progress"),
            }
        }
        let Some(readings) = &update.readings else {
            return;
        };
        if let Some(positions) = &readings.positions {
            self.observe_slots(positions, opening);
        }
        for feed in &readings.feeds {
            self.plan(feed);
        }
    }

    fn observe_slots(&mut self, positions: &[Position], opening: Option<&OccupancyStamps>) {
        if let Some(stamps) = opening {
            self.starting_slots(positions, stamps);
            return;
        }
        let running = self.outcome == Outcome::InProgress;
        for slot in &mut self.slots {
            slot.observe(positions, running);
        }
    }

    fn starting_slots(&mut self, positions: &[Position], stamps: &OccupancyStamps) {
        for position in positions {
            let Some(spot) = Spot::new(&position.holder, position.position) else {
                continue;
            };
            if self.slots.iter().any(|slot| slot.spot == spot) {
                continue;
            }
            let Some(position) = spot.unambiguous(positions) else {
                continue;
            };
            if !position.slot.loaded || position.slot.unreported {
                continue;
            }
            let key = (
                position.holder.clone(),
                position.unit_serial.clone(),
                position.position,
            );
            let at = stamps.get(&key).copied();
            self.slots.push(SlotUsage::new(spot, Some(position), at));
        }
    }

    fn plan(&mut self, feed: &Feed) {
        let (Some(spot), Ok(grams)) = (
            Spot::new(&feed.holder, feed.position),
            PlannedGrams::try_from(feed.grams),
        ) else {
            return;
        };
        if let Some(slot) = self.slots.iter_mut().find(|slot| slot.spot == spot) {
            slot.plan(grams);
        } else {
            // Mapping to a port is not a report of the occupant at job start.
            let mut slot = SlotUsage::new(spot, None, None);
            slot.plan(grams);
            self.slots.push(slot);
        }
    }

    pub(super) fn changes(
        &mut self,
        before: &Self,
        subject: Subject,
    ) -> Result<Vec<Revision>, RevisionExhausted> {
        let mut changes = Vec::new();
        for slot in &mut self.slots {
            let previous = before.slots.iter().find(|other| other.spot == slot.spot);
            let prior = previous.map(|slot| slot.facts(before.outcome));
            slot.published = previous.map_or([0; 2], |slot| slot.published);
            slot.collect_changes(prior, self.outcome, subject, &mut changes)?;
        }
        Ok(changes)
    }
}

#[derive(Debug, thiserror::Error)]
#[error("usage fact revision counter exhausted")]
pub(super) struct RevisionExhausted;

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Spot {
    holder: String,
    slot: u32,
}

impl Spot {
    fn new(holder: &str, slot: i32) -> Option<Self> {
        let slot = u32::try_from(slot).ok().filter(|slot| *slot > 0)?;
        (!holder.trim().is_empty()).then(|| Self {
            holder: holder.to_owned(),
            slot,
        })
    }

    fn unambiguous<'a>(&self, positions: &'a [Position]) -> Option<&'a Position> {
        let mut matches = positions
            .iter()
            .filter(|p| p.holder == self.holder && u32::try_from(p.position) == Ok(self.slot));
        let position = matches.next()?;
        if matches.next().is_some() {
            return None;
        }
        if let Some(tag) = reported_tag(position)
            && positions
                .iter()
                .filter(|p| p.slot.loaded && !p.slot.unreported && reported_tag(p) == Some(tag))
                .take(2)
                .count()
                > 1
        {
            return None;
        }
        Some(position)
    }
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
struct SlotUsage {
    spot: Spot,
    original: Option<Occupant>,
    continuity: Continuity,
    percent: Option<Percent>,
    measured: bool,
    plan: Option<f64>,
    /// Once exposed, keep the same fact even if its plan has to be withdrawn.
    plan_was_attributed: bool,
    occupant_fact: Uuid,
    unresolved_fact: Uuid,
    published: [u64; 2],
}

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Continuity {
    Original,
    /// A replacement, empty or unreported slot during the job makes the
    /// job-wide plan ambiguous and ends comparison with initial readings.
    BrokenDuringJob,
    /// A later swap stops new comparisons without retargeting the plan.
    ChangedAfterEnd,
}

type Facts = [(Uuid, Option<Payload>); 2];

impl SlotUsage {
    fn new(spot: Spot, position: Option<&Position>, at: Option<DateTime<Utc>>) -> Self {
        Self {
            spot,
            original: position.map(|p| Occupant {
                serial: serial(p).map(str::to_owned),
                tag: reported_tag(p).cloned(),
                at,
            }),
            continuity: Continuity::Original,
            percent: position.and_then(percent).map(Percent::starting),
            measured: false,
            plan: None,
            plan_was_attributed: false,
            occupant_fact: Uuid::new_v4(),
            unresolved_fact: Uuid::new_v4(),
            published: [0; 2],
        }
    }

    fn observe(&mut self, positions: &[Position], running: bool) {
        let Some(original) = self
            .original
            .as_ref()
            .filter(|_| self.continuity == Continuity::Original)
        else {
            return;
        };
        let reading = self
            .spot
            .unambiguous(positions)
            .filter(|p| original.matches(p));
        let Some(reading) = reading else {
            self.continuity = if running {
                Continuity::BrokenDuringJob
            } else {
                Continuity::ChangedAfterEnd
            };
            return;
        };
        let Some(value) = percent(reading) else {
            return;
        };
        if let Some(percent) = &mut self.percent {
            percent.latest = value;
            self.measured |= percent.latest < percent.start;
        } else if running {
            self.percent = Some(Percent::starting(value));
        }
    }

    fn plan(&mut self, grams: PlannedGrams) {
        self.plan = Some(grams.into());
        self.plan_was_attributed |= self.plan_owner().is_some();
    }

    fn plan_owner(&self) -> Option<&Occupant> {
        self.original.as_ref().filter(|original| {
            self.continuity != Continuity::BrokenDuringJob && original.at.is_some()
        })
    }

    fn facts(&self, outcome: Outcome) -> Facts {
        let plan_owner = self.plan_owner();
        let for_occupant = (self.measured || self.plan_was_attributed).then(|| Payload {
            spot: self.spot.clone(),
            occupant: self.original.clone(),
            // Once the start and latest readings exist, the contract gives
            // measurement precedence over a plan (including a zero drop).
            percent: self.percent,
            grams: plan_owner.and(self.plan),
            outcome,
        });
        let unresolved = self
            .plan
            .filter(|_| plan_owner.is_none())
            .map(|grams| Payload {
                spot: self.spot.clone(),
                occupant: None,
                percent: None,
                grams: Some(grams),
                outcome,
            });
        [
            (self.occupant_fact, for_occupant),
            (self.unresolved_fact, unresolved),
        ]
    }

    fn collect_changes(
        &mut self,
        prior: Option<Facts>,
        outcome: Outcome,
        subject: Subject,
        changes: &mut Vec<Revision>,
    ) -> Result<(), RevisionExhausted> {
        let facts = self.facts(outcome);
        let old = prior.map_or([None, None], |facts| facts.map(|(_, payload)| payload));
        for (((fact, next), previous), revision) in
            facts.into_iter().zip(old).zip(&mut self.published)
        {
            let Some(payload) = next.filter(|next| previous.as_ref() != Some(next)) else {
                continue;
            };
            let incremented = NonZeroU64::new(revision.checked_add(1).ok_or(RevisionExhausted)?)
                .ok_or(RevisionExhausted)?;
            *revision = incremented.get();
            changes.push(Revision {
                fact,
                revision: incremented,
                machine: subject.machine,
                job: subject.job,
                payload,
            });
        }
        Ok(())
    }
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
struct Occupant {
    serial: Option<String>,
    tag: Option<SlotTag>,
    at: Option<DateTime<Utc>>,
}

impl Occupant {
    fn matches(&self, p: &Position) -> bool {
        p.slot.loaded
            && !p.slot.unreported
            && serial(p) == self.serial.as_deref()
            && reported_tag(p) == self.tag.as_ref()
    }
}

fn serial(position: &Position) -> Option<&str> {
    position
        .unit_serial
        .as_deref()
        .filter(|s| !s.trim().is_empty())
}

fn reported_tag(position: &Position) -> Option<&SlotTag> {
    position
        .slot
        .tag
        .as_ref()
        .filter(|tag| !tag.kind.trim().is_empty() && !tag.value.trim().is_empty())
}

fn percent(position: &Position) -> Option<f64> {
    let tag = reported_tag(position).filter(|tag| tag.kind == "bambu_rfid")?;
    let value = position.slot.remaining?;
    match RemainingPercent::try_from(value) {
        Ok(valid) => Some(valid.into()),
        Err(_) => {
            tracing::debug!(tag_kind = %tag.kind, "printer returned out-of-range usage percentage");
            None
        }
    }
}

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
struct Percent {
    start: f64,
    latest: f64,
}

impl Percent {
    fn starting(value: f64) -> Self {
        Self {
            start: value,
            latest: value,
        }
    }
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
struct Payload {
    spot: Spot,
    occupant: Option<Occupant>,
    percent: Option<Percent>,
    grams: Option<f64>,
    outcome: Outcome,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Revision {
    fact: Uuid,
    revision: NonZeroU64,
    machine: Uuid,
    job: Uuid,
    payload: Payload,
}
