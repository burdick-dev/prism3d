//! What the jobs a printer runs store (#7): the `jobs` rows and their `job_events`. The session's
//! jobs decide what each poll means; this is how it is written and read back.

use sqlx::PgPool;
use uuid::Uuid;

use super::errors;
use super::status::PrinterStatus;

/// An error as one job records it once: Prism3D's message, and the printer's code or words.
pub(super) type Noted = (String, Option<String>, Option<String>);

/// A job as its session keeps it: an open one, or the one it last ended.
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub(super) struct Open {
    pub id: Uuid,
    pub printer_job_id: Option<String>,
    pub name: Option<String>,
    pub paused: bool,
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
pub(super) async fn insert_job(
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

pub(super) async fn event(pool: &PgPool, job: Uuid, kind: &str) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    insert_event(&mut tx, job, kind).await?;
    tx.commit().await
}

/// Ends a job, with the event for how it ended when the printer said.
pub(super) async fn close(pool: &PgPool, job: Uuid, end: Option<&str>) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    if let Some(kind) = end {
        insert_event(&mut tx, job, kind).await?;
    }
    sqlx::query("update jobs set ended_at = now() where id = $1")
        .bind(job)
        .execute(&mut *tx)
        .await?;
    tx.commit().await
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
        "select id, printer_job_id, name, false as paused from jobs \
         where printer_id = $1 and ended_at is not null order by ended_at desc limit 1",
    )
    .bind(printer)
    .fetch_optional(pool)
    .await
}
