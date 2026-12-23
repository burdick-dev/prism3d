mod maintenance;

use std::future::Future;
use std::pin::Pin;

use prism3d_contracts::machines::usage_v1::{
    ChangePage, CommittedChange, Cursor, FilamentUsageGrant, History, MachinesUsageAccess,
    PAGE_LIMIT, ReadError, ReplayWindow, UsageReader, VERSION,
};
use serde_json::Value;
use sqlx::types::Json;
use sqlx::{PgPool, PgTransaction};
use uuid::Uuid;

use super::Subject;
use super::evidence::{Outcome, Revision, State};

pub(super) async fn load(tx: &mut PgTransaction<'_>, job: Uuid) -> sqlx::Result<State> {
    let (evidence, progress, ended, finished): (Option<Json<State>>, Option<f64>, bool, bool) =
        sqlx::query_as(
            "select e.evidence, j.usage_progress, j.ended_at is not null,
                    exists (select from job_events where job_id = j.id and kind = 'finished')
             from jobs j left join job_usage_evidence e on e.job_id = j.id
             where j.id = $1 for update of j",
        )
        .bind(job)
        .fetch_one(&mut **tx)
        .await?;
    if let Some(Json(evidence)) = evidence {
        return Ok(evidence);
    }
    let mut state = State::default();
    state.progress = progress;
    // An already-ended job from before cutover has no usage evidence to
    // bootstrap, but late metadata must not reopen its outcome.
    state.outcome = match (ended, finished) {
        (false, _) => Outcome::InProgress,
        (true, true) => Outcome::Finished,
        (true, false) => Outcome::EndedWithoutSuccess,
    };
    Ok(state)
}

pub(super) async fn save(
    tx: &mut PgTransaction<'_>,
    subject: Subject,
    before: &State,
    mut next: State,
) -> sqlx::Result<()> {
    if &next == before {
        return Ok(());
    }
    let revisions = next
        .changes(before, subject)
        .map_err(|error| sqlx::Error::Encode(Box::new(error)))?;
    if next.progress != before.progress {
        sqlx::query("update jobs set usage_progress = $2 where id = $1")
            .bind(subject.job)
            .bind(next.progress)
            .execute(&mut **tx)
            .await?;
    }
    sqlx::query(
        "insert into job_usage_evidence (job_id, evidence) values ($1, $2)
         on conflict (job_id) do update set evidence = excluded.evidence",
    )
    .bind(subject.job)
    .bind(Json(next))
    .execute(&mut **tx)
    .await?;
    append(tx, revisions).await
}

async fn append(tx: &mut PgTransaction<'_>, revisions: Vec<Revision>) -> sqlx::Result<()> {
    if revisions.is_empty() {
        return Ok(());
    }
    // The singleton row serializes allocation through commit. A rollback
    // leaves both the tail and all positions available to the next writer.
    let affected = sqlx::query(
        "with stream as (
            update machines_usage_stream
            set tail = tail + jsonb_array_length($1)
            where singleton returning tail
         )
         insert into machines_usage_changes (position, record_version, payload)
         select stream.tail - jsonb_array_length($1) + items.ordinality, $2, items.payload
         from stream cross join jsonb_array_elements($1) with ordinality items(payload, ordinality)",
    )
    .bind(Json(revisions))
    .bind(i32::from(VERSION))
    .execute(&mut **tx)
    .await?
    .rows_affected();
    if affected == 0 {
        return Err(sqlx::Error::RowNotFound);
    }
    Ok(())
}

/// Read-only access to Machines' durable usage stream, scoped to the paired Filament grant.
pub struct UsageFeed {
    pool: PgPool,
    access: MachinesUsageAccess,
}

impl UsageFeed {
    /// Bind the local Machines store and the release's matching access verifier.
    pub fn new(pool: PgPool, access: MachinesUsageAccess) -> Self {
        Self { pool, access }
    }

    async fn read(&self, after: Option<Cursor>) -> Result<ChangePage, ReadError> {
        let mut tx = self.pool.begin().await.map_err(unavailable)?;
        sqlx::query("set transaction isolation level repeatable read read only")
            .execute(&mut *tx)
            .await
            .map_err(unavailable)?;
        let (source, generation, floor, tail): (Uuid, Uuid, i64, i64) = sqlx::query_as(
            "select source, generation, floor, tail from machines_usage_stream where singleton",
        )
        .fetch_one(&mut *tx)
        .await
        .map_err(unavailable)?;
        let window = ReplayWindow {
            history: History {
                source: source.into(),
                generation: generation.into(),
            },
            floor: floor.try_into().map_err(|_| ReadError::InvalidHistory)?,
            tail: tail.try_into().map_err(|_| ReadError::InvalidHistory)?,
        };
        let start = window.resume_after(after)?;
        let rows: Vec<StoredChange> = sqlx::query_as(
            "select position, record_version, payload from machines_usage_changes
             where position > $1 and position <= $2 order by position limit $3",
        )
        .bind(i64::try_from(start).map_err(|_| ReadError::InvalidHistory)?)
        .bind(tail)
        .bind(i64::try_from(PAGE_LIMIT).map_err(|_| ReadError::InvalidHistory)?)
        .fetch_all(&mut *tx)
        .await
        .map_err(unavailable)?;
        tx.commit().await.map_err(unavailable)?;
        ChangePage::from_committed(
            window,
            after,
            rows.into_iter()
                .map(StoredChange::decode)
                .collect::<Result<_, _>>()?,
        )
    }
}

impl UsageReader for UsageFeed {
    fn read_changes(
        &self,
        grant: &FilamentUsageGrant,
        after: Option<Cursor>,
    ) -> Pin<Box<dyn Future<Output = Result<ChangePage, ReadError>> + Send + '_>> {
        let authorized = self.access.authorize(grant);
        Box::pin(async move {
            authorized?;
            self.read(after).await
        })
    }
}

#[derive(sqlx::FromRow)]
struct StoredChange {
    position: i64,
    record_version: i32,
    payload: Json<Value>,
}

impl StoredChange {
    fn decode(self) -> Result<CommittedChange, ReadError> {
        let record_version = self
            .record_version
            .try_into()
            .map_err(|_| ReadError::InvalidHistory)?;
        if record_version != VERSION {
            return Err(ReadError::UnsupportedRecordVersion(record_version));
        }
        let revision: Revision = serde_json::from_value(self.payload.0).map_err(|error| {
            tracing::warn!(%error, "could not decode retained usage revision");
            ReadError::InvalidHistory
        })?;
        Ok(CommittedChange {
            position: self
                .position
                .try_into()
                .map_err(|_| ReadError::InvalidHistory)?,
            record_version,
            usage: revision.try_into()?,
        })
    }
}

fn unavailable(error: sqlx::Error) -> ReadError {
    tracing::warn!(%error, "Machines usage history unavailable");
    ReadError::Unavailable
}
