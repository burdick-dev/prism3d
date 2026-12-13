//! A spool's Recent prints (#12, Figma 261:2730): the jobs it fed, newest first, with how each went
//! and the grams taken off it. The job's name, printer and end are read from the printer service's
//! `jobs` and `job_events`, and how far it got from `job_usage`; this service writes none of them.

use chrono::DateTime;
use chrono::Utc;
use serde::Serialize;
use sqlx::Postgres;
use sqlx::Transaction;
use uuid::Uuid;

/// How many prints the spool page lists.
const SHOWN: i64 = 4;

/// One print the spool fed.
#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct Print {
    pub job_id: Uuid,
    /// The job's name as the printer gave it.
    pub name: Option<String>,
    /// The printer's name when the job started.
    pub printer: Option<String>,
    /// When it ended, or when it started while it is printing.
    pub at: DateTime<Utc>,
    /// `printing`, `finished`, `failed`, `stopped`, or `ended` when the printer did not say how.
    pub state: String,
    /// How far it got, from 0 to 1, when the printer said.
    pub progress: Option<f64>,
    /// The grams taken off the spool so far; `None` when not measured.
    pub grams: Option<f64>,
}

/// The spool's latest prints.
pub async fn recent(
    tx: &mut Transaction<'_, Postgres>,
    spool: Uuid,
) -> Result<Vec<Print>, sqlx::Error> {
    sqlx::query_as(
        "select j.id as job_id, j.name, j.printer_name as printer, \
         coalesce(j.ended_at, j.started_at) as at, \
         case when j.ended_at is null then 'printing' else coalesce( \
           (select case e.kind when 'finished' then 'finished' when 'stopped' then 'stopped' \
                   else 'failed' end \
            from job_events e where e.job_id = j.id and e.kind in ('finished', 'stopped', 'failed') \
            order by e.occurred_at desc limit 1), 'ended') end as state, \
         (select max(u.progress) from job_usage u where u.job_id = j.id) as progress, \
         sum(sp.grams)::float8 as grams \
         from spool_prints sp join jobs j on j.id = sp.job_id \
         where sp.spool_id = $1 \
         group by j.id \
         order by coalesce(j.ended_at, j.started_at) desc, j.id limit $2",
    )
    .bind(spool)
    .bind(SHOWN)
    .fetch_all(&mut **tx)
    .await
}
