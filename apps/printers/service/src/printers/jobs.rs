//! The jobs a printer runs, as its session sees them (#7). A job opens when the printer starts
//! printing and records started, paused, resumed, the errors the printer raised, and how it ended:
//! finished, stopped by a person, or failed. The printer service does not have to have started the
//! print.
//!
//! A poll from a printer that cannot be reached changes nothing, so a dropped connection neither
//! ends a job nor starts another. A job is matched by the printer's own id for it when the printer
//! gives one, else by its name, so a service restarted mid-print carries on with the same job.

mod printing_usage;

use sqlx::PgPool;
use uuid::Uuid;

use self::printing_usage::PendingEnd;
use super::errors;
use super::job_records::Noted;
use super::job_records::Open;
use super::job_records::event;
use super::job_records::insert_error;
use super::job_records::insert_job;
use super::job_records::last_ended;
use super::job_records::noted;
use super::job_records::open_job;
use super::status::PrinterStatus;
use super::usage::{OccupancyStamps, Sample, Usage};

/// One printer's open job, kept by its session.
pub(super) struct Jobs {
    printer: Uuid,
    pub(super) recorder: super::timelapses::Recorder,
    preparation: Option<(Uuid, Uuid)>,
    /// Native video matching requires uninterrupted observation, not
    /// just a plausible filename or a job reloaded after restart.
    continuous: bool,
    open: Option<Open>,
    /// The errors the open job has recorded.
    noted: Vec<Noted>,
    /// False until the job left open by an earlier session has been read.
    loaded: bool,
    /// The job last ended with how it ended, while the printer may still report it; after a
    /// restart, the printer's latest ended job.
    ended: Option<Open>,
    /// What the open or just ended job used.
    usage: Usage,
    /// If a terminal commit fails, retry this observation, not a later poll
    /// from idle or a replacement job.
    pending_end: Option<PendingEnd>,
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
            recorder: Default::default(),
            preparation: None,
            continuous: false,
            open: None,
            noted: Vec::new(),
            loaded: false,
            ended: None,
            usage: Usage::default(),
            pending_end: None,
        }
    }

    /// Return the active job only for accepted printing reports. Replays
    /// must not contribute a layer to a newer print of the same filename.
    #[cfg(test)]
    pub(super) async fn observe(
        &mut self,
        pool: &PgPool,
        update: &PrinterStatus,
    ) -> Result<Option<Uuid>, sqlx::Error> {
        self.observe_with_occupancy(pool, update, &OccupancyStamps::new())
            .await
    }

    pub(super) async fn observe_with_occupancy(
        &mut self,
        pool: &PgPool,
        update: &PrinterStatus,
        occupancy: &OccupancyStamps,
    ) -> Result<Option<Uuid>, sqlx::Error> {
        self.preparation = None;
        if !self.loaded {
            self.load(pool).await?;
        }
        self.commit_end(pool).await?;
        if update.state == "unavailable" {
            self.continuous = false;
        } else if self
            .open
            .as_ref()
            .is_some_and(|open| open.retired_binding.is_some())
        {
            // A reused filename, native ID or tag from a different binding
            // is not late evidence about the previous physical print.
            self.end(pool, None, None).await?;
        }
        let step = step(self.open.as_ref(), update);
        if self.replayed(pool, update, step).await? {
            self.continuous = false;
            return Ok(None);
        }
        if !matches!(step, Step::Start | Step::Replace | Step::Close) {
            self.note_flow(pool, update).await?;
            self.try_note_errors(pool, update).await;
        }
        if matches!(step, Step::Nothing | Step::Pause | Step::Resume) {
            self.note_usage(pool, update).await;
        }
        self.take(pool, Sample { update, occupancy }, step).await?;
        self.preparation = self.open.as_mut().and_then(|job| job.preparing(update));
        if matches!(step, Step::Start | Step::Replace) {
            self.try_note_errors(pool, update).await;
        }
        Ok(self.layer_job(update))
    }

    fn layer_job(&self, update: &PrinterStatus) -> Option<Uuid> {
        self.open
            .as_ref()
            .filter(|job| {
                job.capture_layers
                    && update.state != "unavailable"
                    && update.job_state.as_deref() == Some("printing")
            })
            .map(|job| job.id)
    }

    pub(super) fn take_preparation(&mut self) -> Option<(Uuid, Uuid)> {
        self.preparation.take()
    }

    /// Check a newly encountered native ID before opening, replacing or
    /// identifying a job. Ordinary polls of a known job need no lookup.
    async fn replayed(
        &self,
        pool: &PgPool,
        update: &PrinterStatus,
        step: Step,
    ) -> sqlx::Result<bool> {
        let Some(native) = update.job_id.as_deref().filter(|id| !id.is_empty()) else {
            return Ok(false);
        };
        let unidentified = self
            .open
            .as_ref()
            .is_some_and(|job| job.printer_job_id.is_none());
        if unidentified || matches!(step, Step::Start | Step::Replace | Step::Close) {
            return super::job_records::already_ended(pool, self.printer, native).await;
        }
        Ok(false)
    }

    /// A terminal poll may be the first positive reading. After the job is
    /// closed only a matching native ID can supply late flow evidence.
    async fn note_flow(&mut self, pool: &PgPool, update: &PrinterStatus) -> sqlx::Result<()> {
        if !update.filament_flowed || update.state == "unavailable" || !names_a_job(update) {
            return Ok(());
        }
        let job = match &mut self.open {
            Some(open) => Some(open).filter(|job| same(job, update)),
            None if matches!(
                update.job_state.as_deref(),
                Some("complete" | "cancelled" | "error")
            ) =>
            {
                self.ended.as_mut().filter(|ended| {
                    update.job_id.is_some() && ended.printer_job_id == update.job_id
                })
            }
            None => None,
        };
        if let Some(job) = job.filter(|job| job.awaiting_flow) {
            super::job_records::first_flow(pool, job.id).await?;
            job.awaiting_flow = false;
        }
        Ok(())
    }

    /// Reads the job an earlier session left open, or else the printer's latest ended job.
    async fn load(&mut self, pool: &PgPool) -> Result<(), sqlx::Error> {
        self.open = open_job(pool, self.printer).await?;
        match &self.open {
            Some(open) => self.noted = noted(pool, open.id).await?,
            None => self.ended = last_ended(pool, self.printer).await?,
        }
        self.loaded = true;
        Ok(())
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
        sample: Sample<'_>,
        step: Step,
    ) -> Result<(), sqlx::Error> {
        let update = sample.update;
        match step {
            Step::Nothing => self.identify(pool, update).await,
            Step::Start => self.start(pool, sample).await,
            Step::Replace => {
                self.end(pool, None, None).await?;
                self.start(pool, sample).await
            }
            Step::Pause => {
                self.identify(pool, update).await?;
                self.pause(pool, true).await
            }
            Step::Resume => {
                self.identify(pool, update).await?;
                self.pause(pool, false).await
            }
            Step::End(end) => {
                self.continuous &= update.job_id.as_deref().is_some_and(|id| !id.is_empty());
                self.end(pool, Some(end), Some(update)).await
            }
            Step::Close => self.end(pool, None, None).await,
        }
    }

    async fn start(&mut self, pool: &PgPool, sample: Sample<'_>) -> Result<(), sqlx::Error> {
        self.open = Some(insert_job(pool, self.printer, sample).await?);
        self.continuous = sample
            .update
            .job_id
            .as_deref()
            .is_some_and(|id| !id.is_empty());
        self.noted.clear();
        self.ended = None;
        self.usage.committed();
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

/// Whether `update` names its job, by the printer's id or by name.
fn names_a_job(update: &PrinterStatus) -> bool {
    update.job_id.is_some() || update.job_name.is_some()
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

#[cfg(test)]
#[path = "jobs_tests.rs"]
mod tests;
