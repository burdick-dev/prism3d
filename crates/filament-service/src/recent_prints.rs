//! A spool's Recent prints (#12, Figma 261:2730): the jobs it fed, newest first, with how each went
//! and the grams taken off it. The job's name, printer and end are read from the printer service's
//! `jobs` and `job_events`, and how far it got from `job_usage`; this service writes none of them.
//! A print a public API client reported (`client_prints`) is listed with them, by the name, printer
//! and outcome the client gave, as of its latest report.

use std::collections::HashMap;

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
    /// `printing`, `finished`, `failed`, `stopped`, or `ended` when the printer did not say how. A
    /// client's cancelled print is `stopped`.
    pub state: String,
    /// How far it got, from 0 to 1, when the printer said.
    pub progress: Option<f64>,
    /// The grams taken off the spool so far; `None` when not measured.
    pub grams: Option<f64>,
}

#[derive(sqlx::FromRow)]
struct SpoolPrint {
    spool_id: Uuid,
    #[sqlx(flatten)]
    print: Print,
}

/// Each requested spool's latest prints, with the limit applied separately to each spool.
pub async fn recent(
    tx: &mut Transaction<'_, Postgres>,
    spools: &[Uuid],
) -> Result<HashMap<Uuid, Vec<Print>>, sqlx::Error> {
    let rows: Vec<SpoolPrint> = sqlx::query_as(
        "select requested.id as spool_id, p.* \
         from (select distinct unnest($1::uuid[]) as id) requested \
         cross join lateral (select * from (( \
             select j.id as job_id, j.name, j.printer_name as printer, \
             coalesce(j.ended_at, j.started_at) as at, \
             case when j.ended_at is null then 'printing' else coalesce( \
               (select case e.kind when 'finished' then 'finished' when 'stopped' then 'stopped' \
                       else 'failed' end \
                from job_events e where e.job_id = j.id and e.kind in ('finished', 'stopped', 'failed') \
                order by e.occurred_at desc limit 1), 'ended') end as state, \
             (select max(u.progress) from job_usage u where u.job_id = j.id) as progress, \
             sum(sp.grams)::float8 as grams \
             from spool_prints sp join jobs j on j.id = sp.job_id \
             where sp.spool_id = requested.id \
             group by j.id order by at desc, j.id limit $2 \
           ) union all ( \
             select cp.id, cp.name, cp.printer, cp.updated_at, \
             case cp.outcome when 'cancelled' then 'stopped' else coalesce(cp.outcome, 'ended') end, \
             null::float8, cp.grams::float8 \
             from client_prints cp where cp.spool_id = requested.id \
             order by cp.updated_at desc, cp.id limit $2 \
           )) both_kinds order by at desc, job_id limit $2 \
         ) p order by requested.id, p.at desc, p.job_id",
    )
    .bind(spools)
    .bind(SHOWN)
    .fetch_all(&mut **tx)
    .await?;
    let mut grouped: HashMap<_, Vec<_>> = HashMap::new();
    for SpoolPrint { spool_id, print } in rows {
        grouped.entry(spool_id).or_default().push(print);
    }
    Ok(grouped)
}
