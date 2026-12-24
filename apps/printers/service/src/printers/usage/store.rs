mod maintenance;

use std::future::Future;
use std::pin::Pin;

use prism3d_contracts::machines::usage_v1::{
    ChangePage, CommittedChange, Cursor, FilamentUsageGrant, History, MachinesUsageAccess,
    ReadError, ReplayWindow, UsageReader, VERSION,
};
use sea_query::{Expr, ExprTrait, Func, JoinType, LockType, OnConflict, Order, Query};
use serde_json::Value;
use sqlx::types::Json;
use uuid::Uuid;

use crate::database::{Engine, Pool, Transaction, query_tx};
use crate::printers::replay;

use super::Subject;
use super::evidence::{Outcome, Revision, State};

pub(super) async fn load(tx: &mut Transaction<'_>, job: Uuid) -> sqlx::Result<State> {
    let finished = Query::select()
        .expr(1)
        .from("job_events")
        .and_where(Expr::col("job_id").equals(("j", "id")))
        .and_where(Expr::col("kind").eq("finished"))
        .take();
    let mut statement = Query::select();
    statement
        .columns([("e", "evidence"), ("j", "usage_progress")])
        .expr(Expr::col(("j", "ended_at")).is_not_null())
        .expr(Expr::exists(finished))
        .from_as("jobs", "j")
        .join_as(
            JoinType::LeftJoin,
            "job_usage_evidence",
            "e",
            Expr::col(("e", "job_id")).equals(("j", "id")),
        )
        .and_where(Expr::col(("j", "id")).eq(job));
    if tx.engine() == Engine::Postgres {
        statement.lock_with_tables(LockType::Update, ["j"]);
    }
    let (evidence, progress, ended, finished): (Option<Json<State>>, Option<f64>, bool, bool) =
        query_tx!(tx, statement, query_as_with, fetch_one)?;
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
    tx: &mut Transaction<'_>,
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
        let statement = Query::update()
            .table("jobs")
            .value("usage_progress", next.progress)
            .and_where(Expr::col("id").eq(subject.job))
            .take();
        query_tx!(tx, statement, query_with, execute)?;
    }
    let evidence =
        serde_json::to_value(next).map_err(|error| sqlx::Error::Encode(Box::new(error)))?;
    let statement = Query::insert()
        .into_table("job_usage_evidence")
        .columns(["job_id", "evidence"])
        .values([Expr::val(subject.job), Expr::val(evidence)])
        .expect("the evidence row contains its job key")
        .on_conflict(
            OnConflict::column("job_id")
                .update_column("evidence")
                .to_owned(),
        )
        .take();
    query_tx!(tx, statement, query_with, execute)?;
    append_revisions(tx, revisions).await
}

async fn append_revisions(tx: &mut Transaction<'_>, revisions: Vec<Revision>) -> sqlx::Result<()> {
    if revisions.is_empty() {
        return Ok(());
    }
    match tx {
        Transaction::Postgres(tx) => append_postgres(tx, revisions).await,
        Transaction::Sqlite(..) => append_sqlite(tx, revisions).await,
    }
}

async fn append_postgres(
    tx: &mut sqlx::PgTransaction<'_>,
    revisions: Vec<Revision>,
) -> sqlx::Result<()> {
    // The singleton row serializes allocation through commit. A rollback
    // leaves both the tail and all positions available to the next writer.
    // PostgreSQL's data-modifying CTE and JSON ordinality assign the positions
    // to this exact batch in input order, in one statement.
    // ast-grep-ignore: owner-handwritten-query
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

async fn append_sqlite(tx: &mut Transaction<'_>, revisions: Vec<Revision>) -> sqlx::Result<()> {
    let count =
        i64::try_from(revisions.len()).map_err(|error| sqlx::Error::Encode(Box::new(error)))?;
    let batch =
        serde_json::to_value(revisions).map_err(|error| sqlx::Error::Encode(Box::new(error)))?;
    // BEGIN IMMEDIATE serializes the tail update and batch insert through
    // commit. Bound the addition so SQLite cannot promote it to a REAL.
    let advance = Query::update()
        .table("machines_usage_stream")
        .value("tail", Expr::col("tail").add(count))
        .and_where(Expr::col("singleton"))
        .and_where(Expr::col("tail").lte(i64::MAX - count))
        .returning_col("tail")
        .take();
    let tail: i64 = query_tx!(tx, advance, query_scalar_with, fetch_one)?;
    // The JSON array key is its zero-based index; positions remain in the
    // exact revision order without relying on the row order of json_each.
    let items = Query::select()
        .expr(Expr::val(tail - count + 1).add(Expr::col(("items", "key"))))
        .expr(i32::from(VERSION))
        .column(("items", "value"))
        .from_function(Func::cust("json_each").arg(batch), "items")
        .take();
    let statement = Query::insert()
        .into_table("machines_usage_changes")
        .columns(["position", "record_version", "payload"])
        .select_from(items)
        .expect("each usage change column has one value")
        .take();
    query_tx!(tx, statement, query_with, execute)?;
    Ok(())
}

/// Read-only access to Machines' durable usage stream, scoped to the paired Filament grant.
pub struct UsageFeed {
    pool: Pool,
    access: MachinesUsageAccess,
}

impl UsageFeed {
    /// Bind the local Machines store and the release's matching access verifier.
    pub fn new(pool: Pool, access: MachinesUsageAccess) -> Self {
        Self { pool, access }
    }

    async fn read(&self, after: Option<Cursor>) -> Result<ChangePage, ReadError> {
        let mut tx = self.pool.read().await.map_err(unavailable)?;
        let statement = Query::select()
            .columns(["source", "generation", "floor", "tail"])
            .from("machines_usage_stream")
            .and_where(Expr::col("singleton"))
            .take();
        let (source, generation, floor, tail): (Uuid, Uuid, i64, i64) =
            query_tx!(&mut tx, statement, query_as_with, fetch_one).map_err(unavailable)?;
        let window = ReplayWindow {
            history: History {
                source: source.into(),
                generation: generation.into(),
            },
            floor: floor.try_into().map_err(replay::invalid("usage floor"))?,
            tail: tail.try_into().map_err(replay::invalid("usage tail"))?,
        };
        let start = i64::try_from(window.resume_after(after)?)
            .map_err(replay::invalid("usage resume position"))?;
        let statement = Query::select()
            .columns(["position", "record_version", "payload"])
            .from("machines_usage_changes")
            .and_where(Expr::col("position").gt(start))
            .and_where(Expr::col("position").lte(tail))
            .order_by("position", Order::Asc)
            .limit(replay::sql_page_limit())
            .take();
        let rows: Vec<StoredChange> =
            query_tx!(&mut tx, statement, query_as_with, fetch_all).map_err(unavailable)?;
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
            .map_err(replay::invalid("usage record version"))?;
        if record_version != VERSION {
            return Err(ReadError::UnsupportedRecordVersion(record_version));
        }
        let revision: Revision = replay::decode("usage revision", self.payload.0)?;
        Ok(CommittedChange {
            position: self
                .position
                .try_into()
                .map_err(replay::invalid("usage position"))?,
            record_version,
            usage: revision.try_into()?,
        })
    }
}

fn unavailable(error: sqlx::Error) -> ReadError {
    tracing::warn!(%error, "Machines usage history unavailable");
    ReadError::Unavailable
}
