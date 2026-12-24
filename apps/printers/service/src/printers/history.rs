//! Sampled readings, for the graphs in the temperature and fan panels (ADR 0013). The printer
//! service keeps one sample an interval of each connected printer's readings, and
//! deletes samples past the retention period. Only the current job and when the last sample was
//! taken are kept in memory.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::Mutex;

use serde::Serialize;
use uuid::Uuid;

use super::status::PrinterStatus;
use super::status::Readings;
use crate::database::Pool;
use shape::shape;

mod store;
pub use store::{clear, keep};

/// How often a printer's readings are sampled, in seconds: far coarser than a poll, and fine
/// enough that the shortest range still holds a few hundred samples.
const EVERY: i64 = 60;
/// How long samples are kept, in seconds: the longest range.
const KEPT: i64 = 7 * 24 * 60 * 60;
/// Samples further apart than this have a gap between them, such as while the printer was off.
const GAP: i64 = EVERY * 5 / 2;
/// About the most points one answer carries; longer ranges are averaged down to this many, plus
/// the gaps in them.
const MOST_POINTS: usize = 360;

#[derive(Clone, Default)]
pub struct History {
    tracks: Arc<Mutex<HashMap<Uuid, Track>>>,
}

#[derive(Default)]
struct Track {
    /// When the last sample was taken, in Unix seconds.
    sampled: Option<i64>,
    /// When samples past the retention period were last deleted, in Unix seconds.
    expired: Option<i64>,
    /// When the current job started, in Unix seconds, while there is one.
    job: Option<(Option<String>, i64)>,
}

/// One series' value and target, by key: a toolhead's label, `nozzle`, `bed`, `chamber`, or
/// `fan:` and a fan's label.
pub type Reading = (String, f64, Option<f64>);

/// What to keep: when, and each series the poll read. With no readings, only the samples past
/// the retention period are deleted.
pub struct Sample {
    at: i64,
    readings: Vec<Reading>,
}

/// Which stretch of time a graph shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
pub enum Range {
    /// From the current job's start; with no current job, the last 24 hours.
    #[serde(rename = "print")]
    Print,
    #[serde(rename = "6h")]
    SixHours,
    #[serde(rename = "24h")]
    Day,
    #[serde(rename = "48h")]
    TwoDays,
    #[serde(rename = "7d")]
    Week,
}

impl Range {
    fn seconds(self) -> i64 {
        const HOUR: i64 = 60 * 60;
        match self {
            Range::SixHours => 6 * HOUR,
            Range::Print | Range::Day => 24 * HOUR,
            Range::TwoDays => 48 * HOUR,
            Range::Week => KEPT,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct View {
    pub from: i64,
    pub to: i64,
    /// When the current job started, or `None` when there is no current job.
    pub job_started: Option<i64>,
    /// In time order. A `None` value is a gap: the line breaks there.
    pub points: Vec<Point>,
    /// Worked out from every sample in the range, before averaging.
    pub stats: Option<Stats>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Point {
    pub at: i64,
    pub value: Option<f64>,
    pub target: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Stats {
    pub now: f64,
    pub avg: f64,
    pub min: f64,
    pub max: f64,
}

impl History {
    pub fn forget(&self, id: Uuid) {
        self.tracks.lock().expect("history").remove(&id);
    }

    /// Follows the printer's job, and gives what to keep once an interval: a sample while the
    /// printer answers and the poll read its heaters, and the expiry of old samples regardless.
    pub fn note(&self, id: Uuid, status: &PrinterStatus, now: i64) -> Option<Sample> {
        let mut tracks = self.tracks.lock().expect("history");
        let track = tracks.entry(id).or_default();
        let due = |last: Option<i64>| last.is_none_or(|last| now - last >= EVERY);
        let mut readings = Vec::new();
        // While the printer does not answer, its job is not known to have ended.
        if status.state != "unavailable" {
            track.job = next_job(track.job.take(), status, now);
            readings = status.readings.as_ref().map(series).unwrap_or_default();
        }
        if readings.is_empty() || !due(track.sampled) {
            readings.clear();
            if !due(track.expired) {
                return None;
            }
        } else {
            track.sampled = Some(now);
        }
        track.expired = Some(now);
        Some(Sample { at: now, readings })
    }

    /// One series over a range, from the samples kept.
    pub async fn series(
        &self,
        pool: &Pool,
        id: Uuid,
        key: &str,
        range: Range,
        now: i64,
    ) -> sqlx::Result<View> {
        let job_started = match self.job_started(id) {
            Some(start) => Some(
                store::open_job_start(pool, id)
                    .await?
                    .map_or(start, |open| std::cmp::min(open, start)),
            ),
            None => None,
        };
        let from = window(range, job_started, now);
        let raw = store::samples(pool, id, key, from).await?;
        Ok(shape(raw, from, now, job_started))
    }

    /// When the printer's current job started, while there is one.
    fn job_started(&self, id: Uuid) -> Option<i64> {
        let tracks = self.tracks.lock().expect("history");
        tracks.get(&id)?.job.as_ref().map(|(_, start)| *start)
    }
}

/// Where a range starts: This print from the job's start, at most as far back as samples are kept,
/// and the last 24 hours with no current job.
fn window(range: Range, job_started: Option<i64>, now: i64) -> i64 {
    match (range, job_started) {
        (Range::Print, Some(start)) => start.clamp(now - KEPT, now),
        _ => now - range.seconds(),
    }
}

/// The current job and when it started: the same job carries on, a new one starts at its printed
/// time before now, and none is current once the printer reports no job printing or paused.
fn next_job(
    job: Option<(Option<String>, i64)>,
    status: &PrinterStatus,
    now: i64,
) -> Option<(Option<String>, i64)> {
    let current = matches!(status.job_state.as_deref(), Some("printing" | "paused"));
    match job {
        Some((name, start)) if current && name == status.job_name => Some((name, start)),
        _ if current => {
            let printed = status.print_duration.unwrap_or(0.0).max(0.0);
            // A printed time no clock could count starts the job now.
            let printed = crate::numbers::truncated::<i64>(printed.round()).unwrap_or(0);
            Some((status.job_name.clone(), now - printed))
        }
        _ => None,
    }
}

/// Each series a poll read, as kept in a sample.
fn series(readings: &Readings) -> Vec<Reading> {
    let mut values = Vec::new();
    if readings.toolheads.is_empty() {
        values.extend(
            readings
                .nozzle
                .map(|value| ("nozzle".to_string(), value, None)),
        );
    }
    values.extend(readings.toolheads.iter().filter_map(|toolhead| {
        let value = toolhead.temperature?;
        Some((toolhead.label.clone(), value, toolhead.target))
    }));
    values.extend(readings.bed.map(|value| ("bed".to_string(), value, None)));
    values.extend(
        readings
            .chamber
            .map(|value| ("chamber".to_string(), value, None)),
    );
    let fans = readings.details.fans.iter();
    values.extend(fans.map(|fan| (format!("fan:{}", fan.label), fan.percent, None)));
    values
}

#[path = "history_shape.rs"]
mod shape;

/// Seconds since the Unix epoch, by the wall clock.
pub(crate) fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| {
            i64::try_from(since.as_secs()).unwrap_or(i64::MAX)
        })
}

#[cfg(test)]
#[path = "history_tests.rs"]
mod tests;
