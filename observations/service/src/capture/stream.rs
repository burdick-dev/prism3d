use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    num::NonZeroU16,
};

use chrono::{DateTime, TimeDelta, Utc};
use prism3d_contracts::observations::{
    capture_v1::{
        Configuration, Consumer, Eligibility, PURPOSES, Phase, Purpose, RuleInput, Sampling,
    },
    measurements_v1::{Observation, ProducerAccess, Reading, Series},
};

/// Destinations selected for this input. Empty means no recording, not
/// unavailable live status. The pre-event buffer is maintained by the owner.
pub type Selection = BTreeSet<Purpose>;

pub(super) struct Stream {
    pub access: ProducerAccess,
    pub consumers: Vec<Consumer>,
    pub phase: Phase,
    // Earliest effective time for the next control change. Not a lower
    // bound on observation times: late inputs still use each slot's window.
    pub watermark: DateTime<Utc>,
    pub buffer: VecDeque<Observation>,
    pub rules: Vec<RuleInput>,
    slots: BTreeMap<Purpose, Slot>,
}

impl Stream {
    pub fn new(
        access: ProducerAccess,
        consumers: Vec<Consumer>,
        phase: Phase,
        at: DateTime<Utc>,
    ) -> Self {
        let mut rules = Vec::new();
        for consumer in &consumers {
            for &requirement in &consumer.requirements {
                rules.push(RuleInput {
                    binding: consumer.scope,
                    requirement,
                    eligibility: Eligibility::Disabled,
                    interrupted: false,
                });
            }
        }
        Self {
            access,
            consumers,
            phase,
            watermark: at,
            buffer: VecDeque::new(),
            rules,
            slots: BTreeMap::new(),
        }
    }

    pub fn configure(
        &mut self,
        series: Series,
        config: &Configuration,
        phase: Phase,
        at: DateTime<Utc>,
    ) {
        self.phase = phase;
        self.watermark = at;
        for purpose in PURPOSES {
            let mode = config.resolve(series, phase, purpose).sampling;
            let slot = self
                .slots
                .entry(purpose)
                .or_insert_with(|| Slot::new(mode, at));
            if slot.mode != mode {
                // An unrelated edit must not reset an interval or cause a
                // repeated unchanged reading to be retained.
                slot.mode = mode;
                slot.since = at;
                slot.baseline = Baseline::default();
            }
            slot.interrupted |= mode == Sampling::Off;
            if purpose == Purpose::Detector {
                self.update_rules(mode);
            }
        }
    }

    fn update_rules(&mut self, mode: Sampling) {
        for rule in &mut self.rules {
            rule.eligibility = rule.requirement.detail.check(mode);
            rule.interrupted |= rule.eligibility != Eligibility::Sufficient;
        }
    }

    pub fn interrupted(&self, purpose: Purpose) -> Option<bool> {
        self.slots.get(&purpose).map(|slot| slot.interrupted)
    }

    pub fn select(&mut self, input: Observation, limit: NonZeroU16) -> Selection {
        let mut selected = Selection::new();
        for (&purpose, slot) in &mut self.slots {
            let decision = slot.decide(input);
            if decision.keep {
                selected.insert(purpose);
                self.watermark = self.watermark.max(input.observed_at);
            } else if purpose == Purpose::Archive {
                // A selectively sampled archive cannot claim received fidelity.
                slot.interrupted = true;
            }
            slot.interrupted |= decision.lost.is_some();
            if purpose == Purpose::Detector
                && let Some(lost) = decision.lost
            {
                interrupt(&mut self.rules, lost);
            }
        }
        if selected.contains(&Purpose::PreEvent) {
            if self.buffer.len() == usize::from(limit.get()) {
                self.buffer.pop_front();
            }
            self.buffer.push_back(input);
        }
        selected
    }
}

fn interrupt(rules: &mut [RuleInput], lost: DateTime<Utc>) {
    for rule in rules {
        rule.interrupted |= rule.binding.contains(lost);
    }
}

struct Slot {
    mode: Sampling,
    since: DateTime<Utc>,
    baseline: Baseline,
    interrupted: bool,
}

struct Decision {
    keep: bool,
    lost: Option<DateTime<Utc>>,
}

impl Slot {
    fn new(mode: Sampling, since: DateTime<Utc>) -> Self {
        Self {
            mode,
            since,
            baseline: Baseline::default(),
            interrupted: false,
        }
    }

    fn decide(&mut self, input: Observation) -> Decision {
        if input.observed_at < self.since {
            return Decision {
                keep: false,
                lost: Some(input.observed_at),
            };
        }
        match self.mode {
            Sampling::Off => Decision {
                keep: false,
                lost: None,
            },
            Sampling::Full => Decision {
                keep: true,
                lost: None,
            },
            Sampling::OnChange => self.baseline.sample(input, None),
            Sampling::IntervalSeconds(seconds) => self
                .baseline
                .sample(input, Some(TimeDelta::seconds(i64::from(seconds.get())))),
        }
    }
}

#[derive(Default)]
struct Baseline {
    newest: Option<(DateTime<Utc>, Reading)>,
    arrival: Option<Reading>,
    skipped: Option<DateTime<Utc>>,
}

impl Baseline {
    // Compare consecutive arrivals inside a delayed batch, but also
    // preserve the first change when event time catches up again.
    fn edge(&self, input: Observation, interval: Option<TimeDelta>) -> bool {
        let changed = |last| match interval {
            None => last != input.reading,
            Some(_) => (last == Reading::Unavailable) != (input.reading == Reading::Unavailable),
        };
        self.arrival.is_none_or(changed)
            || self
                .newest
                .is_some_and(|(time, last)| input.observed_at >= time && changed(last))
    }

    fn sample(&mut self, input: Observation, interval: Option<TimeDelta>) -> Decision {
        let at = input.observed_at;
        let edge = self.edge(input, interval);
        let due = self
            .newest
            .zip(interval)
            .is_some_and(|((time, _), span)| at - time >= span);
        let keep = edge || due;
        self.arrival = Some(input.reading);
        if (keep || interval.is_none()) && self.newest.is_none_or(|(time, _)| at >= time) {
            self.newest = Some((at, input.reading));
        }
        // A late edge may reveal that a previously skipped observation
        // was the recovery. Signal uncertainty; never reconstruct it.
        let lost = self.skipped.filter(|time| edge && at < *time);
        if !keep {
            self.skipped = Some(self.skipped.map_or(at, |time| time.max(at)));
        }
        Decision { keep, lost }
    }
}
