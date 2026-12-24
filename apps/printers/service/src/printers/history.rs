//! Sampled readings, for the graphs in the temperature and fan panels (ADR 0013). The printer
//! service keeps one sample an interval of each connected printer's readings in Postgres, and
//! deletes samples past the retention period. Only the current job and when the last sample was
//! taken are kept in memory.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::Mutex;

use sea_query::{Expr, ExprTrait, Func, Order, PostgresQueryBuilder, Query};
use sea_query_sqlx::SqlxBinder;
use serde::Serialize;
use sqlx::{AssertSqlSafe, PgPool};
use uuid::Uuid;

use super::status::PrinterStatus;
use super::status::Readings;
use super::store::Connection;
use shape::shape;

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
        pool: &PgPool,
        id: Uuid,
        key: &str,
        range: Range,
        now: i64,
    ) -> sqlx::Result<View> {
        let job_started = match self.job_started(id) {
            Some(start) => Some(
                open_job_start(pool, id)
                    .await?
                    .map_or(start, |open| std::cmp::min(open, start)),
            ),
            None => None,
        };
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

/// Deletes a printer's samples, as when it is pointed at what may be another machine: in the same
/// transaction as that edit, after it. Its old session keeps nothing after, as `keep` waits on the
/// edit's lock and writes only for the connection the printer still has.
pub async fn clear(pool: impl sqlx::PgExecutor<'_>, id: Uuid) -> sqlx::Result<()> {
    let (sql, args) = Query::delete()
        .from_table("readings")
        .and_where(Expr::col("printer_id").eq(id))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(pool)
        .await
        .map(|_| ())
}

/// Keeps a sample's readings and deletes the printer's samples past the retention period. A
/// printer removed or pointed elsewhere meanwhile keeps nothing from this machine.
pub async fn keep(pool: &PgPool, printer: &Connection, sample: Option<Sample>) {
    let Some(sample) = sample else {
        return;
    };
    let id = printer.id;
    let at = sample.at;
    let kept = keep_samples(pool, printer, sample).await;
    let (sql, args) = Query::delete()
        .from_table("readings")
        .and_where(Expr::col("printer_id").eq(id))
        .and_where(Expr::col("at").lt(timestamp(at - KEPT)))
        .build_sqlx(PostgresQueryBuilder);
    let pruned = sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(pool)
        .await
        .map(|_| ());
    if let Err(error) = kept.and(pruned) {
        tracing::warn!(printer = %id, %error, "readings were not kept");
    }
}

async fn keep_samples(pool: &PgPool, printer: &Connection, sample: Sample) -> sqlx::Result<()> {
    if sample.readings.is_empty() {
        return Ok(());
    }
    let (series, rest): (Vec<String>, Vec<(f64, Option<f64>)>) = sample
        .readings
        .into_iter()
        .map(|(key, value, target)| (key, (value, target)))
        .unzip();
    let (values, targets): (Vec<f64>, Vec<Option<f64>>) = rest.into_iter().unzip();
    // PostgreSQL's multi-array unnest zips names, values and nullable targets into one batch.
    // Keep its connection check and row lock in that statement: an edit's `clear` either
    // removes this write, or this write waits and sees the new connection.
    // ast-grep-ignore: owner-handwritten-query
    sqlx::query(
        "insert into readings (printer_id, at, series, value, target)
         select $1, to_timestamp($2::int8), series, value, target
         from unnest($3::text[], $4::float8[], $5::float8[]) as sample (series, value, target)
         where exists (select 1 from printers where id = $1 and address = $6
                       and access_token is not distinct from $7 and serial is not distinct from $8
                       for share)
         on conflict do nothing",
    )
    .bind(printer.id)
    .bind(sample.at)
    .bind(&series)
    .bind(&values)
    .bind(&targets)
    .bind(&printer.address)
    .bind(&printer.token)
    .bind(&printer.serial)
    .execute(pool)
    .await?;
    Ok(())
}

fn timestamp(seconds: i64) -> Expr {
    Func::cust("to_timestamp")
        .arg(Func::cast_as(Expr::val(seconds), "int8"))
        .into()
}

fn epoch_seconds(column: &'static str) -> Expr {
    Func::cast_as(crate::postgres::epoch_numeric(Expr::col(column)), "int8").into()
}

/// When the printer's open job was first seen, which outlasts a restart of the service.
async fn open_job_start(pool: &PgPool, id: Uuid) -> sqlx::Result<Option<i64>> {
    let (sql, args) = Query::select()
        .expr(epoch_seconds("started_at"))
        .from("jobs")
        .and_where(Expr::col("printer_id").eq(id))
        .and_where(Expr::col("ended_at").is_null())
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_optional(pool)
        .await
}

async fn samples(pool: &PgPool, id: Uuid, key: &str, from: i64) -> sqlx::Result<Vec<Point>> {
    let (sql, args) = Query::select()
        .expr(epoch_seconds("at"))
        .columns(["value", "target"])
        .from("readings")
        .and_where(Expr::col("printer_id").eq(id))
        .and_where(Expr::col("series").eq(key))
        .and_where(Expr::col("at").gte(timestamp(from)))
        .order_by("at", Order::Asc)
        .build_sqlx(PostgresQueryBuilder);
    let rows: Vec<(i64, f64, Option<f64>)> = sqlx::query_as_with(AssertSqlSafe(sql), args)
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
