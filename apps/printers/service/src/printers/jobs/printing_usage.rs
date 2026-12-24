//! Route observations only to the job they actually describe, including the
//! terminal observation if recording that job's end takes more than one poll.

use super::{End, Jobs, PrinterStatus};
use crate::database::Pool;
use crate::printers::job_records::close;
use crate::printers::usage::Subject;

pub(super) struct PendingEnd {
    end: Option<End>,
    update: Option<PrinterStatus>,
}

impl Jobs {
    /// Only a matching native ID can revise an ended job. A filename on its
    /// own could belong to a different print that ran during downtime.
    pub(super) async fn note_usage(&mut self, pool: &Pool, update: &PrinterStatus) {
        let job = match update.job_state.as_deref() {
            Some("printing" | "paused") => self.open.as_ref(),
            Some("complete" | "cancelled" | "error") => self
                .ended
                .as_ref()
                .filter(|ended| update.job_id.is_some() && ended.printer_job_id == update.job_id),
            _ => None,
        };
        if let Some(job) = job {
            let subject = Subject {
                machine: self.printer,
                job: job.id,
            };
            if let Err(error) = self.usage.observe(pool, subject, update).await {
                tracing::warn!(printer = %self.printer, %error, "job usage was not recorded");
            }
        }
    }

    pub(super) async fn end(
        &mut self,
        pool: &Pool,
        end: Option<End>,
        update: Option<&PrinterStatus>,
    ) -> sqlx::Result<()> {
        self.pending_end = Some(PendingEnd {
            end,
            update: update.cloned(),
        });
        self.commit_end(pool).await
    }

    /// Forgets the open job only once its outcome and final usage commit.
    pub(super) async fn commit_end(&mut self, pool: &Pool) -> sqlx::Result<()> {
        let (Some(open), Some(pending)) = (self.open.as_ref(), self.pending_end.as_ref()) else {
            return Ok(());
        };
        close(
            pool,
            Subject {
                machine: self.printer,
                job: open.id,
            },
            pending.end.map(End::kind),
            self.continuous,
            &mut self.usage,
            pending.update.as_ref(),
        )
        .await?;
        // A job closed without the printer saying how is not the one it reports now.
        self.ended = pending.end.map(|_| open.clone());
        self.open = None;
        self.pending_end = None;
        self.usage.committed();
        self.noted.clear();
        Ok(())
    }
}
