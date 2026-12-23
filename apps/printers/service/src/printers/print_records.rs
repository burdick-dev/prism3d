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
use sqlx::types::chrono::{DateTime, Utc};
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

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
    sqlx::query(
        "update jobs set recorded_at=now() where id=$1
         and (recording_threshold='acceptance' or (recording_threshold='first_flow' and $2))",
    )
    .bind(job)
    .bind(flow)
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
        let mut tx = self
            .pool
            .begin_with("begin isolation level repeatable read read only")
            .await
            .map_err(unavailable)?;
        let (source, generation, tail): (Uuid, Uuid, i64) = sqlx::query_as(
            "select source, generation, tail from machines_print_stream where singleton",
        )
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
        let start = window.resume_after(after)?;
        let rows = sqlx::query_as::<_, QualifiedJob>(
            "select print_position, id, observed_printer_id, observed_binding,
                    recording_threshold, recorded_at
             from jobs where print_position > $1 and print_position <= $2
             order by print_position limit $3",
        )
        .bind(i64::try_from(start).map_err(replay::invalid("print position"))?)
        .bind(tail)
        .bind(replay::sql_page_limit())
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
