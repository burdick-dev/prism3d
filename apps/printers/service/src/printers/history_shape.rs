//! How a series' samples become a graph: gaps where the printer was not read, averaged down to
//! about as many points as a graph draws, and stats from every sample.

use super::GAP;
use super::MOST_POINTS;
use super::Point;
use super::Stats;
use super::View;
use crate::numbers;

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
    let count = numbers::count(values.len());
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
    let width = (numbers::float(to - from) / numbers::count(MOST_POINTS)).max(1.0);
    let last = i64::try_from(MOST_POINTS - 1).unwrap_or(i64::MAX);
    let mut out: Vec<Point> = Vec::new();
    let mut bucket: Vec<&Point> = Vec::new();
    let mut index = None;
    for point in points {
        let stretch = numbers::float(point.at - from) / width;
        let this = numbers::truncated::<i64>(stretch).map_or(last, |this| this.min(last));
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
        value: Some(values.iter().sum::<f64>() / numbers::count(values.len().max(1))),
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
