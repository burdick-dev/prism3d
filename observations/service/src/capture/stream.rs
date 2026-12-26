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
                slot.previous = None;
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
            if slot.accepts(input) {
                selected.insert(purpose);
                self.watermark = self.watermark.max(input.observed_at);
            } else if purpose == Purpose::Detector && slot.interrupted {
                // A lost input breaks continuity even for rules whose
                // configured sampling remains sufficient.
                self.rules
                    .iter_mut()
                    .for_each(|rule| rule.interrupted = true);
            } else if purpose == Purpose::Archive {
                // A selectively sampled archive cannot claim received fidelity.
                slot.interrupted = true;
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

struct Slot {
    mode: Sampling,
    since: DateTime<Utc>,
    previous: Option<(DateTime<Utc>, Reading)>,
    interrupted: bool,
}

impl Slot {
    fn new(mode: Sampling, since: DateTime<Utc>) -> Self {
        Self {
            mode,
            since,
            previous: None,
            interrupted: false,
        }
    }

    fn accepts(&mut self, input: Observation) -> bool {
        if input.observed_at < self.since {
            self.interrupted = true;
            return false;
        }
        let keep = match self.mode {
            Sampling::Off => return false,
            Sampling::Full => return true,
            Sampling::OnChange => self.previous.is_none_or(|(_, last)| last != input.reading),
            Sampling::IntervalSeconds(seconds) => self.previous.is_none_or(|(time, last)| {
                // Never suppress an outage or the first recovery behind a timer.
                let edge =
                    (last == Reading::Unavailable) != (input.reading == Reading::Unavailable);
                edge || input.observed_at - time >= TimeDelta::seconds(i64::from(seconds.get()))
            }),
        };
        // A late edge can be worth recording, but cannot move the baseline
        // backwards. Unchanged evidence advances the change watermark, never
        // the interval timer (a busy stream would otherwise starve it).
        if (keep || self.mode == Sampling::OnChange)
            && self
                .previous
                .is_none_or(|(time, _)| input.observed_at >= time)
        {
            self.previous = Some((input.observed_at, input.reading));
        }
        keep
    }
}
