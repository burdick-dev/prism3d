//! Read immutable qualification facts from the Machines job journal.
//! Pre-v1 correlation and the live dispatch path are not exposed here.

use std::future::Future;
use std::num::NonZeroU64;
use std::pin::Pin;

use prism3d_contracts::machines::dispatch_v1::MachineBinding;
use prism3d_contracts::machines::print_records_v1::{
    ChangePage, CommittedChange, Cursor, History, MachinesPrintAccess, PrintRecordsReader,
    PrintRevision, ProjectsPrintGrant, ReadError, RecordedPrint, RecordingThreshold, ReplayWindow,
    VERSION,
};
use sea_query::{Expr, ExprTrait, Order, PostgresQueryBuilder, Query};
use sea_query_sqlx::SqlxBinder;
use sqlx::types::chrono::{DateTime, Utc};
use sqlx::{AssertSqlSafe, PgConnection, PgPool};
use uuid::Uuid;

use crate::postgres::read_snapshot;

use super::job_records::print_threshold;
use super::replay;

#[cfg(test)]
mod tests;

/// Qualify a just-opened job in its owner transaction, after the usage writes.
/// The migration assigns a position in the same transaction as this fact.
pub(super) async fn qualify_opening(
    db: &mut PgConnection,
    job: Uuid,
    flow: bool,
) -> sqlx::Result<()> {
    let (sql, args) = Query::update()
        .table("jobs")
        .value("recorded_at", Expr::current_timestamp())
        .and_where(Expr::col("id").eq(job))
        .and_where(
            Expr::col("recording_threshold")
                .eq(print_threshold("acceptance"))
                .or(Expr::col("recording_threshold")
                    .eq(print_threshold("first_flow"))
                    .and(Expr::val(flow))),
        )
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(db)
        .await?;
    Ok(())
}

/// A read-only recorded-print port for a registered Projects consumer.
/// It exposes qualification only; legacy links lack v1 attempt provenance.
pub struct RecordedPrints {
    pool: PgPool,
    access: MachinesPrintAccess,
    verified: History,
}

impl RecordedPrints {
    /// Bind the owner pool and registered reader to independently verified
    /// lineage. The owner must not get that verification from the same
    /// possibly restored database; a mismatch refuses all reads.
    #[must_use]
    pub fn new(pool: PgPool, access: MachinesPrintAccess, verified: History) -> Self {
        Self {
            pool,
            access,
            verified,
        }
    }

    async fn read(&self, after: Option<Cursor>) -> Result<ChangePage, ReadError> {
        let mut tx = read_snapshot(&self.pool).await.map_err(unavailable)?;
        let (sql, args) = Query::select()
            .columns(["source", "generation", "tail"])
            .from("machines_print_stream")
            .and_where(Expr::col("singleton"))
            .build_sqlx(PostgresQueryBuilder);
        let (source, generation, tail): (Uuid, Uuid, i64) =
            sqlx::query_as_with(AssertSqlSafe(sql), args)
                .fetch_one(&mut *tx)
                .await
                .map_err(unavailable)?;
        let history = History {
            source: source.into(),
            generation: generation.into(),
        };
        if history != self.verified {
            return Err(ReadError::DifferentHistory);
        }
        let window = ReplayWindow {
            history,
            // Job history has no pruning today. An unexpected missing
            // position is an error, not a reason to advance the floor.
            floor: 0,
            tail: tail.try_into().map_err(replay::invalid("print tail"))?,
        };
        let start = i64::try_from(window.resume_after(after)?)
            .map_err(replay::invalid("print position"))?;
        let (sql, args) = Query::select()
            .columns([
                "print_position",
                "id",
                "observed_printer_id",
                "observed_binding",
                "recording_threshold",
                "recorded_at",
            ])
            .from("jobs")
            .and_where(Expr::col("print_position").gt(start))
            .and_where(Expr::col("print_position").lte(tail))
            .order_by("print_position", Order::Asc)
            .limit(replay::sql_page_limit())
            .build_sqlx(PostgresQueryBuilder);
        let rows = sqlx::query_as_with::<_, QualifiedJob, _>(AssertSqlSafe(sql), args)
            .fetch_all(&mut *tx)
            .await
            .map_err(unavailable)?;
        tx.commit().await.map_err(unavailable)?;
        ChangePage::from_committed(
            window,
            after,
            rows.into_iter()
                .map(QualifiedJob::decode)
                .collect::<Result<_, _>>()?,
        )
    }
}

impl PrintRecordsReader for RecordedPrints {
    fn read_changes<'a>(
        &'a self,
        grant: &'a ProjectsPrintGrant,
        after: Option<Cursor>,
    ) -> Pin<Box<dyn Future<Output = Result<ChangePage, ReadError>> + Send + 'a>> {
        Box::pin(async move {
            self.access.authorize(grant)?;
            self.read(after).await
        })
    }
}

#[derive(sqlx::Type)]
#[sqlx(type_name = "print_threshold", rename_all = "snake_case")]
enum SavedThreshold {
    Acceptance,
    FirstFlow,
    Completion,
}

#[derive(sqlx::FromRow)]
struct QualifiedJob {
    print_position: i64,
    id: Uuid,
    observed_printer_id: Uuid,
    observed_binding: Uuid,
    recording_threshold: SavedThreshold,
    recorded_at: DateTime<Utc>,
}

impl QualifiedJob {
    fn decode(self) -> Result<CommittedChange, ReadError> {
        let threshold = match self.recording_threshold {
            SavedThreshold::Acceptance => RecordingThreshold::Acceptance,
            SavedThreshold::FirstFlow => RecordingThreshold::FirstFlow,
            SavedThreshold::Completion => RecordingThreshold::Completion,
        };
        let print = RecordedPrint {
            print: self.id.into(),
            target: MachineBinding {
                machine: self.observed_printer_id.into(),
                revision: self.observed_binding.into(),
            },
            threshold,
            recorded_at: self.recorded_at,
        };
        Ok(CommittedChange {
            position: self
                .print_position
                .try_into()
                .map_err(replay::invalid("print position"))?,
            record_version: VERSION,
            record: PrintRevision::from_verified(print, NonZeroU64::MIN, None)?,
        })
    }
}

fn unavailable(error: sqlx::Error) -> ReadError {
    tracing::warn!(%error, "Machines recorded-print history unavailable");
    ReadError::Unavailable
}
