//! Recent readings, for the graphs in the temperature and fan panels. Kept in memory only, for a
//! day: after a restart the history starts again, and the graph marks when it did.

use std::collections::HashMap;
use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::Mutex;

use serde::Serialize;
use uuid::Uuid;

use super::status::PrinterStatus;
use super::status::Readings;

/// How long readings are kept, in seconds.
const KEPT: i64 = 24 * 60 * 60;
/// How often a reading is kept during a print, and otherwise, in seconds.
const WHILE_PRINTING: i64 = 10;
const OTHERWISE: i64 = 60;
/// Readings further apart than this have a gap between them, such as while the printer was off.
const GAP: i64 = OTHERWISE * 5 / 2;
/// About the most points one answer carries; longer ranges are averaged down to this many, plus
/// the gaps in them.
const MOST_POINTS: usize = 360;

#[derive(Clone)]
pub struct History {
    tracks: Arc<Mutex<HashMap<Uuid, Track>>>,
    /// When this service started, in Unix seconds. Nothing before it is known.
    started: i64,
}

#[derive(Default)]
struct Track {
    samples: VecDeque<Sample>,
    /// When the current job started, in Unix seconds, while there is one.
    job: Option<(Option<String>, i64)>,
}

struct Sample {
    at: i64,
    /// Each series' value and target, by key: a toolhead's label, `nozzle`, `bed`, `chamber`, or
    /// `fan:` and a fan's label. A series missing here has no reading at that time.
    readings: Vec<(String, f64, Option<f64>)>,
}

/// Which stretch of time a graph shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Range {
    /// From the current job's start.
    Print,
    /// The last 24 hours.
    Day,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct View {
    pub started: i64,
    pub from: i64,
    pub to: i64,
    /// When the current job started, or `None` when there is no current job.
    pub job_started: Option<i64>,
    /// In time order. A `None` value is a gap: the line breaks there.
    pub points: Vec<Point>,
    /// Worked out from every reading in the range, before averaging.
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
    pub fn new(started: i64) -> Self {
        Self {
            tracks: Arc::new(Mutex::new(HashMap::new())),
            started,
        }
    }

    pub fn forget(&self, id: Uuid) {
        self.tracks.lock().expect("history").remove(&id);
    }

    /// Keeps what one poll read, every 10 seconds during a print and every minute otherwise. A
    /// printer that stops or starts answering is kept at once, so the graph shows the gap.
    pub fn note(&self, id: Uuid, status: &PrinterStatus, now: i64) {
        let mut tracks = self.tracks.lock().expect("history");
        let track = tracks.entry(id).or_default();
        let reachable = status.state != "unavailable";
        // While the printer does not answer, its job is not known to have ended.
        if reachable {
            track.job = next_job(track.job.take(), status, now);
        }
        while track
            .samples
            .front()
            .is_some_and(|first| first.at <= now - KEPT)
        {
            track.samples.pop_front();
        }
        // A poll that did not read the heaters says nothing about them.
        let Some(readings) = status.readings.as_ref() else {
            return;
        };
        let values = if reachable {
            series(readings)
        } else {
            Vec::new()
        };
        let every = if track.job.is_some() {
            WHILE_PRINTING
        } else {
            OTHERWISE
        };
        let changed = track
            .samples
            .back()
            .is_none_or(|last| last.readings.is_empty() != values.is_empty());
        if !changed
            && track
                .samples
                .back()
                .is_some_and(|last| now - last.at < every)
        {
            return;
        }
        track.samples.push_back(Sample {
            at: now,
            readings: values,
        });
    }

    /// One series over a range. With no current job, `Print` shows the last day instead.
    pub fn series(&self, id: Uuid, key: &str, range: Range, now: i64) -> View {
        let tracks = self.tracks.lock().expect("history");
        let track = tracks.get(&id);
        let job_started = track
            .and_then(|track| track.job.as_ref())
            .map(|(_, start)| *start);
        let from = match (range, job_started) {
            (Range::Print, Some(start)) => start.clamp(now - KEPT, now),
            _ => now - KEPT,
        };
        let raw: Vec<Point> = track
            .map(|track| {
                track
                    .samples
                    .iter()
                    .filter(|sample| sample.at >= from)
                    .map(|sample| reading(sample, key))
                    .collect()
            })
            .unwrap_or_default();
        View {
            started: self.started,
            from,
            to: now,
            job_started,
            stats: stats(&raw),
            points: average(&with_gaps(raw), from, now),
        }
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
            Some((status.job_name.clone(), now - printed.round() as i64))
        }
        _ => None,
    }
}

/// Each series a poll read, as kept in a sample.
fn series(readings: &Readings) -> Vec<(String, f64, Option<f64>)> {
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

fn reading(sample: &Sample, key: &str) -> Point {
    let found = sample.readings.iter().find(|(name, _, _)| name == key);
    Point {
        at: sample.at,
        value: found.map(|(_, value, _)| *value),
        target: found.and_then(|(_, _, target)| *target),
    }
}

fn stats(points: &[Point]) -> Option<Stats> {
    let values: Vec<f64> = points.iter().filter_map(|point| point.value).collect();
    let now = *values.last()?;
    let count = values.len() as f64;
    Some(Stats {
        now,
        avg: values.iter().sum::<f64>() / count,
        min: values.iter().copied().fold(f64::INFINITY, f64::min),
        max: values.iter().copied().fold(f64::NEG_INFINITY, f64::max),
    })
}

/// Averages the points into about `MOST_POINTS` equal stretches of time. A gap is never
/// averaged away: it ends the stretch before it and stays a gap.
fn average(points: &[Point], from: i64, to: i64) -> Vec<Point> {
    if points.len() <= MOST_POINTS {
        return points.to_vec();
    }
    let width = ((to - from) as f64 / MOST_POINTS as f64).max(1.0);
    let mut out: Vec<Point> = Vec::new();
    let mut bucket: Vec<&Point> = Vec::new();
    let mut index = None;
    for point in points {
        let this = (((point.at - from) as f64 / width) as i64).min(MOST_POINTS as i64 - 1);
        if point.value.is_none() || index.is_some_and(|index| index != this) {
            if !bucket.is_empty() {
                out.push(merge(&bucket));
            }
            bucket.clear();
        }
        if point.value.is_none() {
            out.push(point.clone());
            index = None;
        } else {
            index = Some(this);
            bucket.push(point);
        }
    }
    if !bucket.is_empty() {
        out.push(merge(&bucket));
    }
    out
}

/// One stretch's average; every point in it has a value.
fn merge(bucket: &[&Point]) -> Point {
    let values: Vec<f64> = bucket.iter().filter_map(|point| point.value).collect();
    Point {
        at: bucket.last().map_or(0, |point| point.at),
        value: Some(values.iter().sum::<f64>() / values.len().max(1) as f64),
        target: bucket.iter().rev().find_map(|point| point.target),
    }
}

/// Puts a gap between readings so far apart that the printer was not being read between them.
fn with_gaps(points: Vec<Point>) -> Vec<Point> {
    let mut out: Vec<Point> = Vec::with_capacity(points.len());
    for point in points {
        if let Some(last) = out.last()
            && last.value.is_some()
            && point.at - last.at > GAP
        {
            out.push(Point {
                at: last.at + 1,
                value: None,
                target: None,
            });
        }
        out.push(point);
    }
    out
}

#[cfg(test)]
#[path = "history_tests.rs"]
mod tests;
