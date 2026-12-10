//! Sampled readings, for the graphs in the temperature and fan panels (ADR 0013). The printer
//! service keeps one sample an interval of each connected printer's readings in Postgres, and
//! deletes samples past the retention period. Only the current job and when the last sample was
//! taken are kept in memory.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::Mutex;

use serde::Serialize;
use sqlx::PgPool;
use uuid::Uuid;

use super::status::PrinterStatus;
use super::status::Readings;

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
    /// When the current job started, in Unix seconds, while there is one.
    job: Option<(Option<String>, i64)>,
}

/// One series' value and target, by key: a toolhead's label, `nozzle`, `bed`, `chamber`, or
/// `fan:` and a fan's label.
pub type Reading = (String, f64, Option<f64>);

/// A sample to keep: when, and each series the poll read.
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

    /// Follows the printer's job, and gives the sample to keep when one is due: once an interval,
    /// while the printer answers and the poll read its heaters.
    pub fn note(&self, id: Uuid, status: &PrinterStatus, now: i64) -> Option<Sample> {
        let mut tracks = self.tracks.lock().expect("history");
        let track = tracks.entry(id).or_default();
        // While the printer does not answer, its job is not known to have ended.
        if status.state == "unavailable" {
            return None;
        }
        track.job = next_job(track.job.take(), status, now);
        let readings = series(status.readings.as_ref()?);
        if readings.is_empty() || track.sampled.is_some_and(|last| now - last < EVERY) {
            return None;
        }
        track.sampled = Some(now);
        Some(Sample { at: now, readings })
    }

    /// One series over a range, from the samples kept.
    pub async fn series(
        &self,
        pool: &PgPool,
        id: Uuid,
        key: &str,
        range: Range,
        now: i64,
    ) -> sqlx::Result<View> {
        let job_started = self.job_started(id);
        let from = window(range, job_started, now);
        let raw = samples(pool, id, key, from).await?;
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

/// What a graph gets: the samples with their gaps, averaged down, and stats from all of them.
fn shape(raw: Vec<Point>, from: i64, to: i64, job_started: Option<i64>) -> View {
    View {
        from,
        to,
        job_started,
        stats: stats(&raw),
        points: average(&with_gaps(raw), from, to),
    }
}

/// Keeps a sample, if there is one, and deletes the printer's samples past the retention period.
/// A printer removed meanwhile keeps nothing: its samples went with it.
pub async fn keep(pool: &PgPool, id: Uuid, sample: Option<Sample>) {
    let Some(sample) = sample else {
        return;
    };
    let (series, rest): (Vec<String>, Vec<(f64, Option<f64>)>) = sample
        .readings
        .into_iter()
        .map(|(key, value, target)| (key, (value, target)))
        .unzip();
    let (values, targets): (Vec<f64>, Vec<Option<f64>>) = rest.into_iter().unzip();
    let kept = sqlx::query(
        "insert into readings (printer_id, at, series, value, target)
         select $1, to_timestamp($2::float8), series, value, target
         from unnest($3::text[], $4::float8[], $5::float8[]) as sample (series, value, target)
         where exists (select 1 from printers where id = $1)
         on conflict do nothing",
    )
    .bind(id)
    .bind(sample.at as f64)
    .bind(&series)
    .bind(&values)
    .bind(&targets)
    .execute(pool)
    .await;
    let pruned =
        sqlx::query("delete from readings where printer_id = $1 and at < to_timestamp($2::float8)")
            .bind(id)
            .bind((sample.at - KEPT) as f64)
            .execute(pool)
            .await;
    if let Err(error) = kept.and(pruned) {
        tracing::warn!(printer = %id, %error, "readings were not kept");
    }
}

async fn samples(pool: &PgPool, id: Uuid, key: &str, from: i64) -> sqlx::Result<Vec<Point>> {
    let rows: Vec<(i64, f64, Option<f64>)> = sqlx::query_as(
        "select extract(epoch from at)::int8, value, target from readings
         where printer_id = $1 and series = $2 and at >= to_timestamp($3::float8)
         order by at",
    )
    .bind(id)
    .bind(key)
    .bind(from as f64)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(at, value, target)| Point {
            at,
            value: Some(value),
            target,
        })
        .collect())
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
