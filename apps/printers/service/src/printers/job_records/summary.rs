use chrono::{DateTime, Utc};
use prism3d_contracts::machines::JobId;
use prism3d_contracts::machines::materials_v1::{JobProgress, JobState, JobSummary};
use sea_query::{Expr, ExprTrait, PostgresQueryBuilder, Query};
use sea_query_sqlx::SqlxBinder;
use sqlx::{AssertSqlSafe, PgPool};
use uuid::Uuid;

use super::read::latest_event;

#[derive(sqlx::FromRow)]
struct Summary {
    name: Option<String>,
    printer_name: Option<String>,
    started_at: DateTime<Utc>,
    ended_at: Option<DateTime<Utc>>,
    latest_event: Option<String>,
    usage_progress: Option<f64>,
}

impl Summary {
    fn into_contract(self, id: JobId) -> JobSummary {
        let state = if self.ended_at.is_none() {
            match self.latest_event.as_deref() {
                Some("paused") => JobState::Paused,
                _ => JobState::Printing,
            }
        } else {
            match self.latest_event.as_deref() {
                Some("finished") => JobState::Finished,
                Some("stopped") => JobState::Stopped,
                Some("failed") => JobState::Failed,
                _ => JobState::EndedWithoutOutcome,
            }
        };
        JobSummary {
            id,
            name: self.name,
            machine_name_at_start: self.printer_name,
            started_at: self.started_at,
            ended_at: self.ended_at,
            state,
            reported_progress: self
                .usage_progress
                .and_then(|p| match JobProgress::try_from(p) {
                    Ok(progress) => Some(progress),
                    Err(error) => {
                        tracing::warn!(%error, "invalid retained job progress");
                        None
                    }
                }),
        }
    }
}

/// Resolve display metadata by the Machines job ID even after machine removal.
pub(in crate::printers) async fn material_job_summary(
    pool: &PgPool,
    job: JobId,
) -> sqlx::Result<Option<JobSummary>> {
    let event = latest_event(
        Expr::col(("j", "id")),
        &["paused", "resumed", "finished", "stopped", "failed"],
    )
    .column("kind")
    .take();
    let (sql, args) = Query::select()
        .columns(
            [
                "name",
                "printer_name",
                "started_at",
                "ended_at",
                "usage_progress",
            ]
            .map(|col| ("j", col)),
        )
        .expr_as(Expr::from(event), "latest_event")
        .from_as("jobs", "j")
        .and_where(Expr::col(("j", "id")).eq(Uuid::from(job)))
        .build_sqlx(PostgresQueryBuilder);
    let summary: Option<Summary> = sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_optional(pool)
        .await?;
    Ok(summary.map(|row| row.into_contract(job)))
}

#[cfg(test)]
mod tests;
