//! What a job used at each AMS position and external holder (#12), written to `job_usage` for the
//! filament service, which takes the grams off the spool that was there. This is the only code
//! that writes that table. It names no spool and writes no spool.
//!
//! When a job starts, each position holding a spool with a Bambu RFID tag and a percent left is
//! recorded with that percent. Each later report updates the percent while the same tag is there,
//! and a position whose percent dropped is one the job used. A position the printer says feeds the
//! job is one it used too, with the grams the slicer planned from it. Nothing is scaled by the
//! job's progress; the progress is kept only to say how far a failed job got.
//!
//! A job's rows are written only when they change, and each write notifies `job_usage` when it
//! commits, with the job's id. A session restarted mid-job reads its rows back, so the percent at
//! the start is the one the job started with.

use sqlx::PgPool;
use uuid::Uuid;

use super::status::Position;
use super::status::PrinterStatus;

/// The channel notified after a job's usage is written.
pub const CHANNEL: &str = "job_usage";

/// The only tag whose spool's percent left counts: Bambu Lab's.
const BAMBU_RFID: &str = "bambu_rfid";

/// One position as the job's record holds it.
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
struct Row {
    holder: String,
    position: i32,
    unit_id: Option<i32>,
    unit_serial: Option<String>,
    tag_kind: Option<String>,
    tag: Option<String>,
    percent_at_start: Option<f64>,
    percent_now: Option<f64>,
    fed: bool,
    slicer_grams: Option<f64>,
}

impl Row {
    /// The position as it is now, with the RFID tag read there whether or not it has a percent.
    fn at(position: &Position) -> Self {
        let tag = position.slot.tag.as_ref();
        Self {
            holder: position.holder.clone(),
            position: position.position,
            unit_id: position.unit_id,
            unit_serial: position.unit_serial.clone(),
            tag_kind: tag.map(|tag| tag.kind.clone()),
            tag: tag.map(|tag| tag.value.clone()),
            percent_at_start: None,
            percent_now: None,
            fed: false,
            slicer_grams: None,
        }
    }
}

/// The job a report is about, as its session's jobs see it.
#[derive(Debug, Clone, Copy)]
pub(super) struct Job {
    pub id: Uuid,
    /// False once the job has ended and the printer still reports it.
    pub running: bool,
}

/// One printer's record of what its current job used.
#[derive(Default)]
pub(super) struct Usage {
    job: Option<Uuid>,
    rows: Vec<Row>,
    progress: Option<f64>,
    /// What was last written, so an unchanged report writes nothing.
    written: Option<(Vec<Row>, Option<f64>)>,
}

impl Usage {
    /// Records what `update` says `job` used. A failed write is tried again on the next report,
    /// and what a job used is written before another job, or none, takes its place.
    pub(super) async fn after_poll(
        &mut self,
        pool: &PgPool,
        printer: Uuid,
        job: Option<Job>,
        update: &PrinterStatus,
    ) -> Result<(), sqlx::Error> {
        if update.state == "unavailable" {
            return Ok(());
        }
        if self.job != job.map(|job| job.id) {
            self.flush(pool, printer).await?;
            *self = Self::default();
        }
        let Some(job) = job else {
            return Ok(());
        };
        if self.job.is_none() {
            self.rows = rows(pool, job.id).await?;
            self.written = Some((self.rows.clone(), None));
            self.job = Some(job.id);
        }
        self.observe(job.running, update);
        self.flush(pool, printer).await
    }

    /// Writes what the job used, when that changed since the last write.
    async fn flush(&mut self, pool: &PgPool, printer: Uuid) -> Result<(), sqlx::Error> {
        let Some(job) = self.job else {
            return Ok(());
        };
        let now = (self.rows.clone(), self.progress);
        if self.rows.is_empty() || self.written.as_ref() == Some(&now) {
            return Ok(());
        }
        write(pool, printer, job, &self.rows, self.progress).await?;
        self.written = Some(now);
        Ok(())
    }

    fn observe(&mut self, running: bool, update: &PrinterStatus) {
        let Some(readings) = update.readings.as_ref() else {
            return;
        };
        if let Some(progress) = update.job_progress.filter(|p| (0.0..=1.0).contains(p)) {
            self.progress = Some(progress);
        }
        let positions = readings.positions.as_deref().unwrap_or_default();
        for position in positions {
            self.read_percent(running, position);
        }
        for feed in &readings.feeds {
            let index = self.index_of(&feed.holder, feed.position).or_else(|| {
                let position = positions
                    .iter()
                    .find(|p| p.holder == feed.holder && p.position == feed.position)?;
                self.rows.push(Row::at(position));
                Some(self.rows.len() - 1)
            });
            if let Some(index) = index {
                self.rows[index].fed = true;
                self.rows[index].slicer_grams = Some(feed.grams);
            }
        }
    }

    /// Notes a tagged spool's percent left: at the start of the job, or later while the same tag
    /// is still there.
    fn read_percent(&mut self, running: bool, position: &Position) {
        let tag = position
            .slot
            .tag
            .as_ref()
            .filter(|tag| tag.kind == BAMBU_RFID);
        let (Some(tag), Some(percent)) = (tag, position.slot.remaining) else {
            return;
        };
        match self.index_of(&position.holder, position.position) {
            Some(index) => {
                let row = &mut self.rows[index];
                let same = row.tag.as_deref() == Some(tag.value.as_str());
                let Some(start) = row.percent_at_start.filter(|_| same) else {
                    return;
                };
                row.percent_now = Some(percent);
                row.fed |= percent < start;
            }
            None if running => self.rows.push(Row {
                tag_kind: Some(tag.kind.clone()),
                tag: Some(tag.value.clone()),
                percent_at_start: Some(percent),
                percent_now: Some(percent),
                ..Row::at(position)
            }),
            None => {}
        }
    }

    fn index_of(&self, holder: &str, position: i32) -> Option<usize> {
        self.rows
            .iter()
            .position(|row| row.holder == holder && row.position == position)
    }
}

/// The rows a job already has, as an earlier session left them.
async fn rows(pool: &PgPool, job: Uuid) -> Result<Vec<Row>, sqlx::Error> {
    sqlx::query_as(
        "select holder, position, unit_id, unit_serial, tag_kind, tag, percent_at_start, \
         percent_now, fed, slicer_grams from job_usage where job_id = $1 order by holder, position",
    )
    .bind(job)
    .fetch_all(pool)
    .await
}

async fn write(
    pool: &PgPool,
    printer: Uuid,
    job: Uuid,
    rows: &[Row],
    progress: Option<f64>,
) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    // A job's rows are unique by holder and position, so one statement never changes a row twice.
    sqlx::query(
        "insert into job_usage (job_id, printer_id, holder, unit_id, unit_serial, position, \
         tag_kind, tag, percent_at_start, percent_now, fed, slicer_grams, progress) \
         select $1, $2, r.holder, r.unit_id, r.unit_serial, r.position, r.tag_kind, r.tag, \
         r.percent_at_start, r.percent_now, r.fed, r.slicer_grams, $3 \
         from unnest($4::text[], $5::int[], $6::text[], $7::int[], $8::text[], $9::text[], \
         $10::float8[], $11::float8[], $12::bool[], $13::float8[]) \
         as r (holder, unit_id, unit_serial, position, tag_kind, tag, percent_at_start, \
         percent_now, fed, slicer_grams) \
         on conflict (job_id, holder, position) do update set \
         percent_now = excluded.percent_now, fed = excluded.fed, \
         slicer_grams = excluded.slicer_grams, progress = excluded.progress, updated_at = now()",
    )
    .bind(job)
    .bind(printer)
    .bind(progress)
    .bind(rows.iter().map(|r| r.holder.as_str()).collect::<Vec<_>>())
    .bind(rows.iter().map(|r| r.unit_id).collect::<Vec<_>>())
    .bind(
        rows.iter()
            .map(|r| r.unit_serial.as_deref())
            .collect::<Vec<_>>(),
    )
    .bind(rows.iter().map(|r| r.position).collect::<Vec<_>>())
    .bind(
        rows.iter()
            .map(|r| r.tag_kind.as_deref())
            .collect::<Vec<_>>(),
    )
    .bind(rows.iter().map(|r| r.tag.as_deref()).collect::<Vec<_>>())
    .bind(rows.iter().map(|r| r.percent_at_start).collect::<Vec<_>>())
    .bind(rows.iter().map(|r| r.percent_now).collect::<Vec<_>>())
    .bind(rows.iter().map(|r| r.fed).collect::<Vec<_>>())
    .bind(rows.iter().map(|r| r.slicer_grams).collect::<Vec<_>>())
    .execute(&mut *tx)
    .await?;
    // Postgres delivers a notice sent in a transaction only when it commits.
    sqlx::query("select pg_notify($1, $2)")
        .bind(CHANNEL)
        .bind(job.to_string())
        .execute(&mut *tx)
        .await?;
    tx.commit().await
}

#[cfg(test)]
#[path = "usage_tests.rs"]
mod tests;
