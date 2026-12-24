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
use sea_query::{Expr, ExprTrait, Func, Order, Query};
use sqlx::types::chrono::{DateTime, Utc};
use uuid::Uuid;

use crate::database::{Pool, Transaction, query_tx};

use super::recording::Threshold;
use super::replay;

#[cfg(test)]
mod tests;

/// Qualify a just-opened job in its owner transaction, after the usage writes.
/// The migration assigns a position in the same transaction as this fact.
pub(super) async fn qualify_opening(
    tx: &mut Transaction<'_>,
    job: Uuid,
    flow: bool,
) -> sqlx::Result<()> {
    let engine = tx.engine();
    let statement = Query::update()
        .table("jobs")
        .value("recorded_at", tx.now())
        .and_where(Expr::col("id").eq(job))
        .and_where(
            Expr::col("recording_threshold")
                .eq(Threshold::Acceptance.expression(engine))
                .or(Expr::col("recording_threshold")
                    .eq(Threshold::FirstFlow.expression(engine))
                    .and(Expr::val(flow))),
        )
        .take();
    query_tx!(tx, statement, query_with, execute)?;
    Ok(())
}

/// A read-only recorded-print port for a registered Projects consumer.
/// It exposes qualification only; legacy links lack v1 attempt provenance.
pub struct RecordedPrints {
    pool: Pool,
    access: MachinesPrintAccess,
    verified: History,
}

impl RecordedPrints {
    /// Bind the owner pool and registered reader to independently verified
    /// lineage. The owner must not get that verification from the same
    /// possibly restored database; a mismatch refuses all reads.
    #[must_use]
    pub fn new(pool: Pool, access: MachinesPrintAccess, verified: History) -> Self {
        Self {
            pool,
            access,
            verified,
        }
    }

    async fn read(&self, after: Option<Cursor>) -> Result<ChangePage, ReadError> {
        let mut tx = self.pool.read().await.map_err(unavailable)?;
        let statement = Query::select()
            .columns(["source", "generation", "tail"])
            .from("machines_print_stream")
            .and_where(Expr::col("singleton"))
            .take();
        let (source, generation, tail): (Uuid, Uuid, i64) =
            query_tx!(&mut tx, statement, query_as_with, fetch_one).map_err(unavailable)?;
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
        let statement = Query::select()
            .columns([
                "print_position",
                "id",
                "observed_printer_id",
                "observed_binding",
                "recorded_at",
            ])
            .expr_as(
                Func::cast_as(Expr::col("recording_threshold"), "text"),
                "recording_threshold",
            )
            .from("jobs")
            .and_where(Expr::col("print_position").gt(start))
            .and_where(Expr::col("print_position").lte(tail))
            .order_by("print_position", Order::Asc)
            .limit(replay::sql_page_limit())
            .take();
        let rows: Vec<QualifiedJob> =
            query_tx!(&mut tx, statement, query_as_with, fetch_all).map_err(unavailable)?;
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

#[derive(sqlx::FromRow)]
struct QualifiedJob {
    print_position: i64,
    id: Uuid,
    observed_printer_id: Uuid,
    observed_binding: Uuid,
    recording_threshold: String,
    recorded_at: DateTime<Utc>,
}

impl QualifiedJob {
    fn decode(self) -> Result<CommittedChange, ReadError> {
        let threshold = match Threshold::decode(&self.recording_threshold).map_err(unavailable)? {
            Threshold::Acceptance => RecordingThreshold::Acceptance,
            Threshold::FirstFlow => RecordingThreshold::FirstFlow,
            Threshold::Completion => RecordingThreshold::Completion,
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
