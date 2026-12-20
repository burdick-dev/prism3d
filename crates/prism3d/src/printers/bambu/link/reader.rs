//! The live report and the reader that accepts updates in wire order.

use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use rumqttc::{Event, EventLoop, Packet};
use serde_json::Value;
use tokio::sync::Notify;
use tokio::time::Instant;

use crate::printers::bambu::{recovery::Recovery, report};
use crate::printers::protocol::{BambuObservation, DeveloperMode, RecordBambuMode};

#[derive(Default)]
pub(super) struct Reports {
    pub(super) data: Value,
    pub(super) observation: BambuObservation,
    pub(super) full: u64,
    pub(super) full_at: Option<Instant>,
    /// Never publish from the old mode while a newer observation is being saved.
    pub(super) saving_mode: bool,
    pub(super) recovery: Recovery,
}

impl Reports {
    pub(super) fn new(conclusive_seen: bool) -> Self {
        Self {
            observation: BambuObservation {
                conclusive_seen,
                ..BambuObservation::default()
            },
            ..Self::default()
        }
    }

    /// Classify the unmerged report: stale keys from the telemetry merge are not evidence.
    /// Ignore deltas before the first full report. After it, a nested `print.fun` counts, but an
    /// info-only root field does not.
    fn prepare(
        &mut self,
        update: &Value,
        saving: bool,
    ) -> Option<(bool, Option<BambuObservation>)> {
        let full = report::is_full(update);
        if !full && self.full == 0 {
            return None;
        }
        let observation = (full || update.pointer("/print/fun").is_some()).then(|| {
            let mode = report::developer_mode(update);
            let observed = BambuObservation {
                mode,
                conclusive_seen: self.observation.conclusive_seen || mode.is_conclusive(),
            };
            // Confirm the first mode for a new link, then only save changes. Repeated status
            // packets neither take the configuration lock nor invalidate concurrent edits.
            self.saving_mode = saving && (self.full == 0 || self.observation != observed);
            self.observation.conclusive_seen = observed.conclusive_seen;
            observed
        });
        Some((full, observation))
    }

    fn keep(
        &mut self,
        update: Value,
        full: bool,
        observation: Option<BambuObservation>,
        received: Instant,
    ) {
        if full {
            self.full += 1;
            self.full_at = Some(received);
        }
        if let Some(observation) = observation {
            self.observation = observation;
            self.saving_mode = false;
            report::forget_fun(&mut self.data);
        }
        self.recovery.observe(
            &update,
            full,
            self.observation.mode == DeveloperMode::On,
            received,
        );
        report::merge(&mut self.data, update);
    }
}

pub(super) async fn read(
    mut events: EventLoop,
    topic: String,
    report: Arc<Mutex<Reports>>,
    heard: Arc<Notify>,
    alive: Arc<AtomicBool>,
    record: Option<RecordBambuMode>,
) {
    while let Ok(event) = events.poll().await {
        let Event::Incoming(Packet::Publish(publish)) = event else {
            continue;
        };
        if publish.retain || publish.topic != topic {
            continue;
        }
        let Ok(update) = serde_json::from_slice::<Value>(&publish.payload) else {
            continue;
        };
        // Waiting for the store to accept the evidence does not make the packet newer.
        let received = Instant::now();
        let (full, observation, saving_mode) = {
            let Ok(mut reports) = report.lock() else {
                break;
            };
            let Some((full, observation)) = reports.prepare(&update, record.is_some()) else {
                continue;
            };
            (full, observation, reports.saving_mode)
        };
        if let (true, Some(record), Some(observed)) = (saving_mode, &record, observation)
            && !record(observed).await
        {
            // The binding changed or the database refused the write. Do not expose this update
            // to a command refresh or publish from the previous report.
            break;
        }
        let Ok(mut reports) = report.lock() else {
            break;
        };
        reports.keep(update, full, observation, received);
        heard.notify_waiters();
    }
    alive.store(false, Ordering::Relaxed);
    heard.notify_waiters();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn updates_before_the_full_report_are_dropped_and_later_ones_merged() {
        let mut reports = Reports::default();
        let partial = serde_json::json!({"print": {"gcode_state": "PAUSE"}});
        assert!(reports.prepare(&partial, false).is_none());
        assert!(reports.data.is_null());
        let full = serde_json::json!({"print": {"fun": "41C18FFF", "gcode_state": "RUNNING"}});
        for update in [full, partial] {
            let (full, observed) = reports.prepare(&update, false).expect("usable report");
            reports.keep(update, full, observed, Instant::now());
        }
        assert_eq!(reports.data["print"]["gcode_state"], "PAUSE");
        assert_eq!(reports.data["print"]["fun"], "41C18FFF");
    }
}
