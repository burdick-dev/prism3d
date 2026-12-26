use prism3d_contracts::observations::measurements_v1::{
    Observation, Series, SourceGeneration, SourceId, WriteError, WriteOutcome,
};
use sea_query::{Expr, ExprTrait, InsertStatement, OnConflict, Query, Returning, UpdateStatement};
use uuid::Uuid;

use super::{Journal, Mode, SAMPLES, SERIES, SOURCES, Store, capability, record, totals};

#[derive(Debug, thiserror::Error)]
pub(crate) enum Error<R = WriteError> {
    #[error(transparent)]
    Admission(#[from] super::Failure),
    #[error(transparent)]
    Database(#[from] sqlx::Error),
    #[error(transparent)]
    Refused(R),
}

impl<R> Error<R> {
    pub(super) fn reason(self, unavailable: R) -> R {
        match self {
            Self::Refused(reason) => reason,
            Self::Admission(error) => {
                tracing::warn!(%error, "Observations write admission failed");
                unavailable
            }
            Self::Database(error) => {
                tracing::warn!(%error, "Observations write failed");
                unavailable
            }
        }
    }
}

impl From<WriteError> for Error {
    fn from(reason: WriteError) -> Self {
        Self::Refused(reason)
    }
}

impl From<Error> for WriteError {
    fn from(error: Error) -> Self {
        error.reason(Self::Unavailable)
    }
}

// Both replacement and submission take the same database write lock. In
// particular it survives cancellation of the submitting future during COMMIT.
pub(super) fn fence(
    source: SourceId,
    generation: SourceGeneration,
    active: bool,
) -> UpdateStatement {
    Query::update()
        .table(SOURCES)
        .value("active", active)
        .and_where(Expr::col("source").eq(Uuid::from(source)))
        .and_where(Expr::col("generation").eq(Uuid::from(generation)))
        .and_where(Expr::col("active").eq(true))
        .take()
}

fn advance(series: Series) -> InsertStatement {
    Query::insert()
        .into_table(SERIES)
        .columns([
            "id",
            "source",
            "generation",
            "device",
            "capability",
            "channel",
            "tail",
        ])
        .values_panic([
            Uuid::new_v4().into(),
            Uuid::from(series.source).into(),
            Uuid::from(series.generation).into(),
            Uuid::from(series.device).into(),
            capability(series.capability).into(),
            Uuid::from(series.channel).into(),
            1_i64.into(),
        ])
        .on_conflict(
            OnConflict::columns(["source", "generation", "device", "capability", "channel"])
                .value("tail", Expr::col((SERIES, "tail")).add(1_i64))
                .to_owned(),
        )
        .returning(Returning::new().columns(["id", "tail"]))
        .take()
}

impl Store {
    pub(crate) async fn activate(
        &self,
        source: SourceId,
        previous: Option<SourceGeneration>,
        next: SourceGeneration,
    ) -> Result<(), Error> {
        let add = Query::insert()
            .into_table(SOURCES)
            .columns(["source", "generation", "active"])
            .values_panic([
                Uuid::from(source).into(),
                Uuid::from(next).into(),
                true.into(),
            ])
            .on_conflict(OnConflict::new().do_nothing().to_owned())
            .take();
        with_backend!(self.begin(Mode::Write).await?, |mut tx, builder| {
            if let Some(old) = previous
                && execute!(tx, builder, fence(source, old, false)) != 1
            {
                return Err(WriteError::StaleSource.into());
            }
            if execute!(tx, builder, add) != 1 {
                return Err(WriteError::StaleSource.into());
            }
            tx.commit().await?;
        });
        Ok(())
    }

    pub(crate) async fn submit(&self, input: Observation) -> Result<WriteOutcome, Error> {
        let s = input.series;
        with_backend!(self.begin(Mode::Write).await?, |mut tx, builder| {
            if execute!(tx, builder, fence(s.source, s.generation, true)) != 1 {
                return Err(WriteError::StaleSource.into());
            }
            let (series_id, position): (Uuid, i64) = fetch!(tx, builder, advance(s), fetch_one);
            let prior = Query::select()
                .columns(record::EVIDENCE)
                .from(SAMPLES)
                .and_where(Expr::col("series_id").eq(series_id))
                .and_where(Expr::col("observation_id").eq(Uuid::from(input.id)))
                .take();
            let saved: Option<record::Record> = fetch!(tx, builder, prior, fetch_optional);
            if let Some(saved) = saved {
                // A retry must not consume the provisional tail, even on conflict.
                tx.rollback().await?;
                let committed = saved.decode(s).ok_or(WriteError::IdentityUnverifiable)?;
                return Ok(input.check_retry(committed)?);
            }
            // The series lock is still held and advance reserved one position.
            // A missing ID is not proof of novelty if the old prefix has holes.
            let journal: Journal = fetch!(tx, builder, totals(s), fetch_one);
            if !journal.complete_through(position - 1) {
                tx.rollback().await?;
                return Err(WriteError::IdentityUnverifiable.into());
            }
            execute!(tx, builder, record::insert(series_id, position, input));
            tx.commit().await?;
        });
        Ok(WriteOutcome::Committed)
    }
}
