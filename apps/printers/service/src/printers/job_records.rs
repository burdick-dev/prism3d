//! What the jobs a printer runs store (#7): the `jobs` rows and their `job_events`. The session's
//! jobs decide what each poll means; this is how it is written and read back.

mod summary;
#[cfg(test)]
mod tests;

use sqlx::{PgPool, PgTransaction};
use uuid::Uuid;

use super::errors;
use super::status::PrinterStatus;
use super::usage::{Sample, Subject, Usage};
pub(super) use summary::material_job_summary;

/// An error as one job records it once: Prism3D's message, and the printer's code or words.
pub(super) type Noted = (String, Option<String>, Option<String>);

/// A job as its session keeps it: an open one, or the one it last ended.
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub(super) struct Open {
    pub id: Uuid,
    pub printer_job_id: Option<String>,
    pub name: Option<String>,
    pub paused: bool,
    pub retired_binding: Option<Uuid>,
    pub awaiting_flow: bool,
    pub capture_layers: bool,
    /// Granted only at job opening. Resuming an open job cannot repeat a photo.
    #[sqlx(skip)]
    pub preparation: Option<Uuid>,
}

impl Open {
    /// The step and layer can arrive in separate reports. Once preparation
    /// passes, a replay of layer zero must never start a check.
    pub(super) fn preparing(&mut self, update: &PrinterStatus) -> Option<(Uuid, Uuid)> {
        let revision = self.preparation?;
        let details = update.readings.as_ref().map(|r| &r.details);
        if update.job_state.as_deref() != Some("printing")
            || update.state == "unavailable"
            || details.and_then(|d| d.layer).is_some_and(|layer| layer > 0)
        {
            self.preparation = None;
            return None;
        }
        let details = details?;
        if details.layer != Some(0) || details.preparing.is_none() {
            return None;
        }
        self.preparation = None;
        Some((self.id, revision))
    }
}

/// Evidence supplied only by an active history entry matching the live
/// device report. Neither an opaque file name nor an acknowledgement is
/// enough to assign a physical observation to a production job.
pub(super) struct DispatchEvidence {
    pub file: String,
    pub transfer: Uuid,
    pub started: f64,
    pub size: i64,
    pub native_id: String,
}

pub(super) async fn correlate(
    pool: &PgPool,
    printer: &super::store::Connection,
    evidence: &DispatchEvidence,
) -> sqlx::Result<()> {
    // Require the exact next native ID in the accepted dispatch window.
    // Clock skew, reprinted files, reused IDs and ambiguous history stay
    // unlinked. A repeated observation must never claim another job.
    sqlx::query(
        "update jobs j set dispatch_review_id=a.review_id
         from production_start_authorizations a
         join production_bed_reviews b on b.id=a.review_id
         where b.printer_id=$1 and b.printer_revision=$2 and b.transfer_id=$3
           and a.result='started' and a.expected_printer_job=$4 and a.original_size=$5
           and $6::float8 between extract(epoch from a.sending_at)::float8
                              and extract(epoch from a.acknowledged_at)::float8 + 2
           and j.printer_id=b.printer_id and j.printer_job_id=a.expected_printer_job
           and j.name=$7 and j.started_at >= a.sending_at and j.ended_at is null
           and j.dispatch_review_id is null
           and not exists(select from jobs prior where prior.dispatch_review_id=a.review_id)
           and not exists(select from jobs other where other.printer_id=$1
                          and other.printer_job_id=$4 and other.id<>j.id)",
    )
    .bind(printer.id)
    .bind(printer.revision)
    .bind(evidence.transfer)
    .bind(&evidence.native_id)
    .bind(evidence.size)
    .bind(evidence.started)
    .bind(&evidence.file)
    .execute(pool)
    .await?;
    Ok(())
}

/// The printer's job that an earlier session left open, with whether it was last paused.
pub(super) async fn open_job(pool: &PgPool, printer: Uuid) -> Result<Option<Open>, sqlx::Error> {
    sqlx::query_as(
        "select j.id, j.printer_job_id, j.name,
                case when j.observed_binding <> p.connection_revision then j.observed_binding end as retired_binding,
                exists(select from timelapses where id=j.id and kind='layers' and state='capturing') as capture_layers,
                recording_threshold is not distinct from 'first_flow' and recorded_at is null as awaiting_flow,
                coalesce((select kind = 'paused' from job_events
                          where job_id = j.id and kind in ('paused', 'resumed')
                          order by occurred_at desc, created_at desc limit 1), false) as paused
         from jobs j join printers p on p.id = j.printer_id
         where j.printer_id = $1 and j.ended_at is null",
    )
    .bind(printer)
    .fetch_optional(pool)
    .await
}

/// A late report from a known, ended job must not reopen it or replace a
/// newer running job. Never deduplicate by filename alone or across bindings.
pub(super) async fn already_ended(
    pool: &PgPool,
    printer: Uuid,
    native: &str,
) -> sqlx::Result<bool> {
    sqlx::query_scalar(
        "select exists(select from jobs j join printers p on p.id=j.printer_id
         where j.printer_id=$1 and j.printer_job_id=$2 and j.ended_at is not null
           and j.observed_binding=p.connection_revision)",
    )
    .bind(printer)
    .bind(native)
    .fetch_one(pool)
    .await
}

/// Opens a job with its started event, keeping the printer's name as it is now.
pub(super) async fn insert_job(
    pool: &PgPool,
    printer: Uuid,
    sample: Sample<'_>,
) -> Result<Open, sqlx::Error> {
    let id = Uuid::new_v4();
    let update = sample.update;
    let mut tx = pool.begin().await?;
    // A running or paused job is evidence of printer acceptance, including
    // a print started elsewhere. Opening and qualification are one commit.
    let awaiting_flow = sqlx::query_scalar(
        "insert into jobs (id, printer_id, name, printer_job_id, printer_name,
                           observed_printer_id, observed_binding, recording_threshold)
         select $1, p.id, $3, $4, p.name, p.id, p.connection_revision, threshold
         from printers p cross join print_recording_policy policy where p.id=$2 and singleton
         for share of policy
         returning recording_threshold='first_flow'",
    )
    .bind(id)
    .bind(printer)
    .bind(&update.job_name)
    .bind(&update.job_id)
    .fetch_one(&mut *tx)
    .await?;
    insert_event(&mut tx, id, "started").await?;
    let capture_layers = super::timelapses::open(&mut tx, id).await?;
    let preparation = super::store::begin_job(&mut tx, printer).await?;
    let paused = update.job_state.as_deref() == Some("paused");
    if paused {
        insert_event(&mut tx, id, "paused").await?;
    }
    Usage::start(
        &mut tx,
        Subject {
            machine: printer,
            job: id,
        },
        sample,
    )
    .await?;
    // Qualify last: opening and closing both write usage before locking the
    // print stream tail, so their owner transactions cannot invert the order.
    super::print_records::qualify_opening(&mut tx, id, update.filament_flowed).await?;
    tx.commit().await?;
    Ok(Open {
        id,
        printer_job_id: update.job_id.clone(),
        name: update.job_name.clone(),
        paused,
        retired_binding: None,
        awaiting_flow: awaiting_flow && !update.filament_flowed,
        capture_layers,
        preparation,
    })
}

/// Preserve the first observation even if the device resets its counter
/// during a pause, disconnect or cancellation.
pub(super) async fn first_flow(pool: &PgPool, job: Uuid) -> sqlx::Result<()> {
    sqlx::query(
        "update jobs set recorded_at=now()
         where id=$1 and recording_threshold='first_flow' and recorded_at is null",
    )
    .bind(job)
    .execute(pool)
    .await?;
    Ok(())
}

pub(super) async fn event(pool: &PgPool, job: Uuid, kind: &str) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    insert_event(&mut tx, job, kind).await?;
    tx.commit().await
}

/// Ends a job, with the event for how it ended when the printer said.
pub(super) async fn close(
    pool: &PgPool,
    subject: Subject,
    end: Option<&str>,
    continuous: bool,
    usage: &mut Usage,
    update: Option<&PrinterStatus>,
) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    let open: bool =
        sqlx::query_scalar("select ended_at is null from jobs where id = $1 for update")
            .bind(subject.job)
            .fetch_one(&mut *tx)
            .await?;
    if open {
        finish(&mut tx, subject, end, continuous, usage, update).await?;
    }
    tx.commit().await
}

async fn finish(
    tx: &mut PgTransaction<'_>,
    subject: Subject,
    end: Option<&str>,
    continuous: bool,
    usage: &mut Usage,
    update: Option<&PrinterStatus>,
) -> sqlx::Result<()> {
    let job = subject.job;
    if let Some(kind) = end {
        insert_event(tx, job, kind).await?;
        if continuous {
            sqlx::query("update timelapses set confirmed_end=true where id=$1 and kind='bambu'")
                .bind(job)
                .execute(&mut **tx)
                .await?;
        }
    }
    let finished = end == Some("finished");
    usage.finish(tx, subject, update, finished).await?;
    sqlx::query(
        "update jobs set ended_at=now(), recorded_at=case
           when recording_threshold='completion' and $2 then now() else recorded_at end
         where id=$1",
    )
    .bind(job)
    .bind(finished)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Retire an open job and its usage on machine removal, in the same owner transaction.
pub(super) async fn close_removed(tx: &mut PgTransaction<'_>, machine: Uuid) -> sqlx::Result<()> {
    let jobs = sqlx::query_scalar(
        "select id from jobs where printer_id = $1 and ended_at is null order by id for update",
    )
    .bind(machine)
    .fetch_all(&mut **tx)
    .await?;
    for job in jobs {
        finish(
            tx,
            Subject { machine, job },
            None,
            false,
            &mut Usage::default(),
            None,
        )
        .await?;
    }
    Ok(())
}

/// The errors a job has recorded.
pub(super) async fn noted(pool: &PgPool, job: Uuid) -> Result<Vec<Noted>, sqlx::Error> {
    sqlx::query_as(
        "select message, code, said from job_events where job_id = $1 and kind = 'error'",
    )
    .bind(job)
    .fetch_all(pool)
    .await
}

pub(super) async fn insert_error(
    pool: &PgPool,
    job: Uuid,
    error: &errors::Shown,
) -> Result<(), sqlx::Error> {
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

/// The printer's latest ended job, so a restarted session can still record what a job the printer
/// reports as ended used.
pub(super) async fn last_ended(pool: &PgPool, printer: Uuid) -> Result<Option<Open>, sqlx::Error> {
    sqlx::query_as(
        "select j.id, j.printer_job_id, j.name, false as paused, false as capture_layers,
                null::uuid as retired_binding,
                recording_threshold is not distinct from 'first_flow' and recorded_at is null as awaiting_flow
         from jobs j join printers p on p.id = j.printer_id
         where j.id = (select id from jobs
                       where printer_id = $1 and ended_at is not null
                       order by ended_at desc limit 1)
           and j.observed_binding = p.connection_revision
           and exists (select from job_events e where e.job_id = j.id
                       and e.kind in ('finished', 'stopped', 'failed'))",
    )
    .bind(printer)
    .fetch_optional(pool)
    .await
}
