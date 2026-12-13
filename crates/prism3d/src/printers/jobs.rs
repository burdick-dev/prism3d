//! The jobs a printer runs, as its session sees them (#7). A job opens when the printer starts
//! printing and records started, paused, resumed, the errors the printer raised, and how it ended:
//! finished, stopped by a person, or failed. The printer service does not have to have started the
//! print.
//!
//! A poll from a printer that cannot be reached changes nothing, so a dropped connection neither
//! ends a job nor starts another. A job is matched by the printer's own id for it when the printer
//! gives one, else by its name, so a service restarted mid-print carries on with the same job.

use sqlx::PgPool;
use uuid::Uuid;

use super::errors;
use super::status::PrinterStatus;
use super::usage;
use super::usage::Usage;

/// An error as one job records it once: Prism3D's message, and the printer's code or words.
type Noted = (String, Option<String>, Option<String>);

/// One printer's open job, kept by its session.
pub(super) struct Jobs {
    printer: Uuid,
    open: Option<Open>,
    /// The errors the open job has recorded.
    noted: Vec<Noted>,
    /// False until the job left open by an earlier session has been read.
    loaded: bool,
    /// The job this session last ended, while the printer may still report it.
    ended: Option<Uuid>,
    /// What the open or just ended job used.
    usage: Usage,
}

/// A job that has started and not ended.
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
struct Open {
    id: Uuid,
    printer_job_id: Option<String>,
    name: Option<String>,
    paused: bool,
}

/// How a job ended, as its event kind says it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum End {
    Finished,
    Stopped,
    Failed,
}

impl End {
    fn kind(self) -> &'static str {
        match self {
            End::Finished => "finished",
            End::Stopped => "stopped",
            End::Failed => "failed",
        }
    }
}

/// What one poll means for the open job.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Nothing,
    Start,
    Pause,
    Resume,
    End(End),
    /// The open job ended without the printer saying how, such as while the service was down.
    Close,
    /// Another job is running: close the open one, as `Close`, and start this one.
    Replace,
}

impl Jobs {
    pub(super) fn new(printer: Uuid) -> Self {
        Self {
            printer,
            open: None,
            noted: Vec::new(),
            loaded: false,
            ended: None,
            usage: Usage::default(),
        }
    }

    /// Records what `update` says about the printer's job.
    pub(super) async fn observe(
        &mut self,
        pool: &PgPool,
        update: &PrinterStatus,
    ) -> Result<(), sqlx::Error> {
        if !self.loaded {
            self.open = open_job(pool, self.printer).await?;
            if let Some(open) = &self.open {
                self.noted = noted(pool, open.id).await?;
            }
            self.loaded = true;
        }
        let step = step(self.open.as_ref(), update);
        if !matches!(step, Step::Start | Step::Replace | Step::Close) {
            self.try_note_errors(pool, update).await;
        }
        self.take(pool, update, step).await?;
        if matches!(step, Step::Start | Step::Replace) {
            self.try_note_errors(pool, update).await;
        }
        self.try_note_usage(pool, update).await;
        Ok(())
    }

    /// Records what the job used without holding up the job itself. A failed write is tried again
    /// on the next poll.
    async fn try_note_usage(&mut self, pool: &PgPool, update: &PrinterStatus) {
        let job = self.reported(update);
        if let Err(error) = self.usage.after_poll(pool, self.printer, job, update).await {
            tracing::warn!(printer = %self.printer, %error, "job usage was not recorded");
        }
    }

    /// The job `update` is about: the open one while it runs, or the one just ended while the
    /// printer still reports how it ended.
    fn reported(&self, update: &PrinterStatus) -> Option<usage::Job> {
        match update.job_state.as_deref() {
            Some("printing" | "paused") => self.open.as_ref().map(|open| usage::Job {
                id: open.id,
                running: true,
            }),
            Some("complete" | "cancelled" | "error") => {
                self.ended.map(|id| usage::Job { id, running: false })
            }
            _ => None,
        }
    }

    /// Records the poll's errors without holding up the job's own start, pause, or end. An error
    /// that is not written is tried again on the next poll while its job is open.
    async fn try_note_errors(&mut self, pool: &PgPool, update: &PrinterStatus) {
        if let Err(error) = self.note_errors(pool, update).await {
            tracing::warn!(printer = %self.printer, %error, "printer error was not recorded");
        }
    }

    async fn take(
        &mut self,
        pool: &PgPool,
        update: &PrinterStatus,
        step: Step,
    ) -> Result<(), sqlx::Error> {
        match step {
            Step::Nothing => self.identify(pool, update).await,
            Step::Start => self.start(pool, update).await,
            Step::Replace => {
                self.end(pool, None).await?;
                self.start(pool, update).await
            }
            Step::Pause => {
                self.identify(pool, update).await?;
                self.pause(pool, true).await
            }
            Step::Resume => {
                self.identify(pool, update).await?;
                self.pause(pool, false).await
            }
            Step::End(end) => self.end(pool, Some(end)).await,
            Step::Close => self.end(pool, None).await,
        }
    }

    async fn start(&mut self, pool: &PgPool, update: &PrinterStatus) -> Result<(), sqlx::Error> {
        self.open = Some(insert_job(pool, self.printer, update).await?);
        self.noted.clear();
        self.ended = None;
        Ok(())
    }

    /// Records each error `update` reports that the open job has not recorded yet, with its level
    /// as the printer's state then makes it.
    async fn note_errors(
        &mut self,
        pool: &PgPool,
        update: &PrinterStatus,
    ) -> Result<(), sqlx::Error> {
        let Some(open) = self.open.as_ref() else {
            return Ok(());
        };
        for error in errors::shown(&update.errors, update.job_state.as_deref()) {
            let key = (
                error.message.to_string(),
                error.code.clone(),
                error.said.clone(),
            );
            if self.noted.contains(&key) {
                continue;
            }
            insert_error(pool, open.id, &error).await?;
            self.noted.push(key);
        }
        Ok(())
    }

    async fn pause(&mut self, pool: &PgPool, paused: bool) -> Result<(), sqlx::Error> {
        let Some(open) = self.open.as_mut() else {
            return Ok(());
        };
        let kind = if paused { "paused" } else { "resumed" };
        event(pool, open.id, kind).await?;
        open.paused = paused;
        Ok(())
    }

    /// Forgets the open job only once it is closed, so a failed write is tried again.
    async fn end(&mut self, pool: &PgPool, end: Option<End>) -> Result<(), sqlx::Error> {
        let Some(open) = self.open.as_ref() else {
            return Ok(());
        };
        close(pool, open.id, end).await?;
        self.ended = Some(open.id);
        self.open = None;
        self.noted.clear();
        Ok(())
    }

    /// Saves the printer's id for the open job once the printer gives one it did not at the start.
    async fn identify(&mut self, pool: &PgPool, update: &PrinterStatus) -> Result<(), sqlx::Error> {
        let Some(open) = self.open.as_mut() else {
            return Ok(());
        };
        let (None, Some(id)) = (&open.printer_job_id, &update.job_id) else {
            return Ok(());
        };
        sqlx::query("update jobs set printer_job_id = $2 where id = $1")
            .bind(open.id)
            .bind(id)
            .execute(pool)
            .await?;
        open.printer_job_id = Some(id.clone());
        Ok(())
    }
}

/// What a poll means for `open`, the job already open, if any.
fn step(open: Option<&Open>, update: &PrinterStatus) -> Step {
    if update.state == "unavailable" {
        return Step::Nothing;
    }
    let running = |paused: bool| match open {
        None => Step::Start,
        Some(open) if !same(open, update) => Step::Replace,
        Some(open) if paused && !open.paused => Step::Pause,
        Some(open) if !paused && open.paused => Step::Resume,
        Some(_) => Step::Nothing,
    };
    let ended = |end: End| match open {
        Some(open) if same(open, update) => Step::End(end),
        Some(_) => Step::Close,
        None => Step::Nothing,
    };
    match update.job_state.as_deref() {
        Some("printing") => running(false),
        Some("paused") => running(true),
        Some("complete") => ended(End::Finished),
        Some("cancelled") => ended(End::Stopped),
        Some("error") => ended(End::Failed),
        _ if open.is_some() => Step::Close,
        _ => Step::Nothing,
    }
}

/// Whether `update` is about the open job: by the printer's id when both have one, else by name.
/// A poll that names no job, as PrusaLink's does once a print is stopped, is about the open one.
fn same(open: &Open, update: &PrinterStatus) -> bool {
    match (&open.printer_job_id, &update.job_id) {
        (Some(open), Some(now)) => open == now,
        _ if update.job_id.is_none() && update.job_name.is_none() => true,
        _ => open.name == update.job_name,
    }
}

/// The printer's job that an earlier session left open, with whether it was last paused.
async fn open_job(pool: &PgPool, printer: Uuid) -> Result<Option<Open>, sqlx::Error> {
    sqlx::query_as(
        "select id, printer_job_id, name,
                coalesce((select kind = 'paused' from job_events
                          where job_id = jobs.id and kind in ('paused', 'resumed')
                          order by occurred_at desc, created_at desc limit 1), false) as paused
         from jobs where printer_id = $1 and ended_at is null",
    )
    .bind(printer)
    .fetch_optional(pool)
    .await
}

/// Opens a job with its started event, keeping the printer's name as it is now.
async fn insert_job(
    pool: &PgPool,
    printer: Uuid,
    update: &PrinterStatus,
) -> Result<Open, sqlx::Error> {
    let id = Uuid::new_v4();
    let mut tx = pool.begin().await?;
    sqlx::query(
        "insert into jobs (id, printer_id, name, printer_job_id, printer_name)
         values ($1, $2, $3, $4, (select name from printers where id = $2))",
    )
    .bind(id)
    .bind(printer)
    .bind(&update.job_name)
    .bind(&update.job_id)
    .execute(&mut *tx)
    .await?;
    insert_event(&mut tx, id, "started").await?;
    // A door already open when the job starts is timed from the start, not from an earlier job.
    sqlx::query(
        "update printers set door_opened_at = CASE WHEN door_opened_at IS NOT NULL THEN now() END
         where id = $1",
    )
    .bind(printer)
    .execute(&mut *tx)
    .await?;
    let paused = update.job_state.as_deref() == Some("paused");
    if paused {
        insert_event(&mut tx, id, "paused").await?;
    }
    tx.commit().await?;
    Ok(Open {
        id,
        printer_job_id: update.job_id.clone(),
        name: update.job_name.clone(),
        paused,
    })
}

async fn event(pool: &PgPool, job: Uuid, kind: &str) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    insert_event(&mut tx, job, kind).await?;
    tx.commit().await
}

/// Ends a job, with how it ended when the printer said.
async fn close(pool: &PgPool, job: Uuid, end: Option<End>) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    if let Some(end) = end {
        insert_event(&mut tx, job, end.kind()).await?;
    }
    sqlx::query("update jobs set ended_at = now() where id = $1")
        .bind(job)
        .execute(&mut *tx)
        .await?;
    tx.commit().await
}

/// The errors a job has recorded.
async fn noted(pool: &PgPool, job: Uuid) -> Result<Vec<Noted>, sqlx::Error> {
    sqlx::query_as(
        "select message, code, said from job_events where job_id = $1 and kind = 'error'",
    )
    .bind(job)
    .fetch_all(pool)
    .await
}

async fn insert_error(pool: &PgPool, job: Uuid, error: &errors::Shown) -> Result<(), sqlx::Error> {
    sqlx::query(
        "insert into job_events (id, job_id, kind, occurred_at, message, level, code, said)
         values ($1, $2, 'error', now(), $3, $4, $5, $6)",
    )
    .bind(Uuid::new_v4())
    .bind(job)
    .bind(error.message)
    .bind(error.level.as_str())
    .bind(&error.code)
    .bind(&error.said)
    .execute(pool)
    .await?;
    Ok(())
}

async fn insert_event(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    job: Uuid,
    kind: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "insert into job_events (id, job_id, kind, occurred_at) values ($1, $2, $3, now())",
    )
    .bind(Uuid::new_v4())
    .bind(job)
    .bind(kind)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

#[cfg(test)]
#[path = "jobs_tests.rs"]
mod tests;
