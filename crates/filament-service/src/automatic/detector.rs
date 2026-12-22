//! Boundaries are the first samples of sustained high and low periods.
//! Confirmation needs fresh readings, not just elapsed wall-clock time.

use chrono::TimeDelta;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{Config, Time};

#[derive(sqlx::FromRow)]
pub(super) struct Sample {
    pub at: Time,
    pub meter: Uuid,
    pub watts: Option<f64>,
    pub energy_meter: Option<Uuid>,
    pub kwh: Option<f64>,
}

#[derive(Deserialize, Serialize, Clone, Copy)]
struct Boundary {
    at: Time,
    energy: Option<(Uuid, f64)>,
}

impl Sample {
    fn boundary(&self) -> Boundary {
        Boundary {
            at: self.at,
            energy: self.energy_meter.zip(self.kwh),
        }
    }
}

#[derive(Deserialize, Serialize)]
pub(super) struct Run {
    pub id: Uuid,
    pub meter: Uuid,
    start: Boundary,
    last: Boundary,
    pub watts: f64,
    pub peak_watts: f64,
    standby: Option<Boundary>,
}

impl Run {
    pub fn started(&self) -> Time {
        self.start.at
    }

    pub fn last_reading(&self) -> Time {
        self.last.at
    }

    fn update(&mut self, sample: &Sample, watts: f64) {
        self.watts = watts;
        self.peak_watts = self.peak_watts.max(watts);
        let next = sample.boundary();
        // A reset can be hidden by a later increase above the initial
        // counter. Once observed, do not report a misleading difference.
        if let (Some((previous, before)), Some((current, after))) = (self.last.energy, next.energy)
            && (previous != current || after < before)
        {
            self.start.energy = None;
        }
        self.last = next;
    }

    fn confirms_end(&mut self, config: &Config) -> bool {
        if self.watts > config.standby_watts {
            self.standby = None;
            return false;
        }
        let low = self.standby.get_or_insert(self.last);
        elapsed(low.at, self.last.at, config.stop_seconds)
    }

    pub fn energy(&self) -> Option<f64> {
        let (first, before) = self.start.energy?;
        let (last, after) = self.standby.unwrap_or(self.last).energy?;
        (first == last && after >= before).then_some(after - before)
    }

    fn finish(self) -> Finished {
        Finished {
            ended_at: self.standby.map(|b| b.at),
            energy_kwh: self.standby.and_then(|_| self.energy()),
            run: self,
        }
    }
}

pub(super) struct Finished {
    pub run: Run,
    pub ended_at: Option<Time>,
    pub energy_kwh: Option<f64>,
}

#[derive(Default, Deserialize, Serialize)]
enum Phase {
    #[default]
    Idle,
    Starting(Run),
    Active(Run),
    // High power on reconnect could still be the same run. Only sustained
    // standby arms a new start, even if the review has already been resolved.
    AwaitStandby(Option<Time>),
}

#[derive(Default, Deserialize, Serialize)]
pub(super) struct Detector {
    last: Option<(Time, Uuid)>,
    phase: Phase,
}

impl Detector {
    pub fn active(&self) -> Option<&Run> {
        match &self.phase {
            Phase::Active(run) => Some(run),
            _ => None,
        }
    }

    pub fn retain_visits_since(&self) -> Option<Time> {
        match &self.phase {
            Phase::Starting(run) | Phase::Active(run) => Some(run.started()),
            _ => None,
        }
    }

    /// A manual finish is not a standby reading. Do not record the tail
    /// of a confirmed or still-confirming cycle as a second session.
    pub fn manual_finish(&mut self) {
        self.phase = Phase::AwaitStandby(None);
    }

    pub fn reconfigure(&mut self) {
        // Re-saving thresholds must not rearm an interrupted run.
        self.phase = match self.phase {
            Phase::AwaitStandby(_) => Phase::AwaitStandby(None),
            _ => Phase::Idle,
        };
    }

    fn interrupt(&mut self) -> Option<Finished> {
        self.phase = match std::mem::take(&mut self.phase) {
            Phase::Active(mut run) => {
                self.phase = Phase::AwaitStandby(None);
                run.standby = None;
                return Some(run.finish());
            }
            Phase::AwaitStandby(_) => Phase::AwaitStandby(None),
            _ => Phase::Idle,
        };
        None
    }

    /// The sensor projection expires after three missed 30-second refreshes.
    pub fn expire(&mut self, now: Time, meter: Option<Uuid>) -> Option<Finished> {
        let (last, previous) = self.last?;
        if meter != Some(previous) || now - last >= TimeDelta::seconds(90) {
            return self.interrupt();
        }
        None
    }

    pub fn observe(&mut self, config: &Config, sample: &Sample) -> Option<Finished> {
        if self.last.is_some_and(|(last, _)| sample.at <= last) {
            return None;
        }
        let interrupted = self.expire(sample.at, Some(sample.meter));
        self.last = Some((sample.at, sample.meter));
        let Some(watts) = sample.watts else {
            return interrupted.or_else(|| self.interrupt());
        };
        self.phase = match std::mem::take(&mut self.phase) {
            Phase::Idle if watts >= config.start_watts => Phase::Starting(Run {
                id: Uuid::new_v4(),
                meter: sample.meter,
                start: sample.boundary(),
                last: sample.boundary(),
                watts,
                peak_watts: watts,
                standby: None,
            }),
            Phase::Starting(mut run) if watts >= config.start_watts => {
                run.update(sample, watts);
                if elapsed(run.started(), sample.at, config.start_seconds) {
                    Phase::Active(run)
                } else {
                    Phase::Starting(run)
                }
            }
            Phase::Active(mut run) => {
                run.update(sample, watts);
                if run.confirms_end(config) {
                    return Some(run.finish());
                }
                Phase::Active(run)
            }
            Phase::AwaitStandby(since) => {
                let low = (watts <= config.standby_watts).then_some(since.unwrap_or(sample.at));
                if low.is_some_and(|at| elapsed(at, sample.at, config.stop_seconds)) {
                    Phase::Idle
                } else {
                    Phase::AwaitStandby(low)
                }
            }
            _ => Phase::Idle,
        };
        interrupted
    }
}

fn elapsed(start: Time, now: Time, seconds: i32) -> bool {
    now - start >= TimeDelta::seconds(seconds.into())
}
