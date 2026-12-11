//! How a series' samples become a graph: gaps where the printer was not read, averaged down to
//! about as many points as a graph draws, and stats from every sample.

use super::GAP;
use super::MOST_POINTS;
use super::Point;
use super::Stats;
use super::View;

/// What a graph gets: the samples with their gaps, averaged down, and stats from all of them.
/// Samples that stopped well before now end in a gap, as the printer is not being read.
pub(super) fn shape(raw: Vec<Point>, from: i64, to: i64, job_started: Option<i64>) -> View {
    let stats = stats(&raw);
    let mut points = with_gaps(raw);
    if let Some(last) = points.last()
        && to - last.at > GAP
    {
        points.push(gap(last));
    }
    View {
        from,
        to,
        job_started,
        stats,
        points: average(&points, from, to),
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
            out.push(gap(last));
        }
        out.push(point);
    }
    out
}

/// A gap just after a sample.
fn gap(last: &Point) -> Point {
    Point {
        at: last.at + 1,
        value: None,
        target: None,
    }
}
