//! A spool's Recent prints (#12, Figma 261:2730): prints reported by public API clients, newest
//! first, with the name, printer and outcome as of the latest report. Bundled with Prism3D, the
//! list also includes jobs from the printer service, with their progress and outcome.

use std::collections::HashMap;

use chrono::DateTime;
use chrono::Utc;
use prism3d_contracts::machines::materials_v1::{JobState, JobSummary};
use serde::Serialize;
use sqlx::Postgres;
use sqlx::Transaction;
use uuid::Uuid;

use crate::Mode;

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

/// Build two literal queries so standalone never asks Postgres to resolve a workshop table.
macro_rules! recent_query {
    ($jobs:literal) => {
        concat!(
            "select requested.id as spool_id, p.* \
             from (select distinct unnest($1::uuid[]) as id) requested \
             cross join lateral (select * from (",
            $jobs,
            "(select cp.id as job_id, cp.name, cp.printer, cp.updated_at as at, \
                 case cp.outcome when 'cancelled' then 'stopped' \
                   else coalesce(cp.outcome, 'ended') end as state, \
                 null::float8 as progress, cp.grams::float8 as grams \
               from client_prints cp where cp.spool_id = requested.id \
               order by cp.updated_at desc, cp.id limit $2) \
             ) prints order by at desc, job_id limit $2 \
             ) p order by requested.id, p.at desc, p.job_id"
        )
    };
}

const BUNDLED: &str = recent_query!(
    "(select sp.job_id, j.name, j.printer, \
         coalesce(j.ended_at, j.started_at, min(sp.usage_at), min(sp.created_at)) as at, \
         coalesce(j.state, case when bool_and(sp.settled) then 'ended' else 'printing' end) as state, \
         j.progress, \
         sum(sp.grams)::float8 as grams \
       from spool_prints sp left join filament_job_display j on j.id = sp.job_id \
       where sp.spool_id = requested.id \
       group by sp.job_id, j.id order by at desc, sp.job_id limit $2) union all "
);

pub(crate) async fn save_summaries<'a>(
    tx: &mut Transaction<'_, Postgres>,
    summaries: impl Iterator<Item = &'a JobSummary>,
) -> Result<(), sqlx::Error> {
    let jobs: Vec<_> = summaries.map(display).collect();
    if jobs.is_empty() {
        return Ok(());
    }
    sqlx::query(
        "insert into filament_job_display
         select * from jsonb_populate_recordset(null::filament_job_display, $1)
         on conflict (id) do update set name = excluded.name, printer = excluded.printer,
             started_at = excluded.started_at, ended_at = excluded.ended_at,
             state = excluded.state, progress = excluded.progress",
    )
    .bind(sqlx::types::Json(jobs))
    .execute(&mut **tx)
    .await?;
    Ok(())
}

fn display(summary: &JobSummary) -> serde_json::Value {
    let state = match summary.state {
        JobState::Printing => "printing",
        JobState::Paused => "paused",
        JobState::Finished => "finished",
        JobState::Stopped => "stopped",
        JobState::Failed => "failed",
        JobState::EndedWithoutOutcome => "ended",
    };
    serde_json::json!({
        "id": Uuid::from(summary.id),
        "name": summary.name,
        "printer": summary.machine_name_at_start,
        "started_at": summary.started_at,
        "ended_at": summary.ended_at,
        "state": state,
        "progress": summary.reported_progress.map(f64::from),
    })
}

/// Each requested spool's latest prints, with the limit applied separately to each spool.
pub async fn recent(
    tx: &mut Transaction<'_, Postgres>,
    spools: &[Uuid],
    mode: Mode,
) -> Result<HashMap<Uuid, Vec<Print>>, sqlx::Error> {
    let query = match mode {
        Mode::Standalone | Mode::HomeAssistant => recent_query!(""),
        Mode::Bundled => BUNDLED,
    };
    let rows: Vec<SpoolPrint> = sqlx::query_as(query)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recent_prints_preserve_each_owner_outcome() {
        let mut job = JobSummary {
            id: Uuid::new_v4().into(),
            name: None,
            machine_name_at_start: None,
            started_at: Utc::now(),
            ended_at: None,
            state: JobState::Printing,
            reported_progress: None,
        };
        for (state, label) in [
            (JobState::Printing, "printing"),
            (JobState::Paused, "paused"),
            (JobState::Finished, "finished"),
            (JobState::Stopped, "stopped"),
            (JobState::Failed, "failed"),
            (JobState::EndedWithoutOutcome, "ended"),
        ] {
            job.state = state;
            let shown = display(&job);
            assert_eq!(shown["id"], Uuid::from(job.id).to_string());
            assert_eq!(shown["state"], label);
        }
    }
}
