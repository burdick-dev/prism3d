mod maintenance;

use std::future::Future;
use std::pin::Pin;

use prism3d_contracts::machines::usage_v1::{
    ChangePage, CommittedChange, Cursor, FilamentUsageGrant, History, MachinesUsageAccess,
    ReadError, ReplayWindow, UsageReader, VERSION,
};
use sea_query::{
    Expr, ExprTrait, JoinType, LockType, OnConflict, Order, PostgresQueryBuilder, Query,
};
use sea_query_sqlx::SqlxBinder;
use serde_json::Value;
use sqlx::types::Json;
use sqlx::{AssertSqlSafe, PgPool, PgTransaction};
use uuid::Uuid;

use crate::printers::replay;

use super::Subject;
use super::evidence::{Outcome, Revision, State};

pub(super) async fn load(tx: &mut PgTransaction<'_>, job: Uuid) -> sqlx::Result<State> {
    let finished = Query::select()
        .expr(1)
        .from("job_events")
        .and_where(Expr::col("job_id").equals(("j", "id")))
        .and_where(Expr::col("kind").eq("finished"))
        .take();
    let (sql, args) = Query::select()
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
        .and_where(Expr::col(("j", "id")).eq(job))
        .lock_with_tables(LockType::Update, ["j"])
        .build_sqlx(PostgresQueryBuilder);
    let (evidence, progress, ended, finished): (Option<Json<State>>, Option<f64>, bool, bool) =
        sqlx::query_as_with(AssertSqlSafe(sql), args)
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
        let (sql, args) = Query::update()
            .table("jobs")
            .value("usage_progress", next.progress)
            .and_where(Expr::col("id").eq(subject.job))
            .build_sqlx(PostgresQueryBuilder);
        sqlx::query_with(AssertSqlSafe(sql), args)
            .execute(&mut **tx)
            .await?;
    }
    let evidence =
        serde_json::to_value(next).map_err(|error| sqlx::Error::Encode(Box::new(error)))?;
    let (sql, args) = Query::insert()
        .into_table("job_usage_evidence")
        .columns(["job_id", "evidence"])
        .values([Expr::val(subject.job), Expr::val(evidence)])
        .expect("the evidence row contains its job key")
        .on_conflict(
            OnConflict::column("job_id")
                .update_column("evidence")
                .to_owned(),
        )
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut **tx)
        .await?;
    append_revisions(tx, revisions).await
}

async fn append_revisions(
    tx: &mut PgTransaction<'_>,
    revisions: Vec<Revision>,
) -> sqlx::Result<()> {
    if revisions.is_empty() {
        return Ok(());
    }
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
        set_replay_snapshot(&mut tx).await.map_err(unavailable)?;
        let (sql, args) = Query::select()
            .columns(["source", "generation", "floor", "tail"])
            .from("machines_usage_stream")
            .and_where(Expr::col("singleton"))
            .build_sqlx(PostgresQueryBuilder);
        let (source, generation, floor, tail): (Uuid, Uuid, i64, i64) =
            sqlx::query_as_with(AssertSqlSafe(sql), args)
                .fetch_one(&mut *tx)
                .await
                .map_err(unavailable)?;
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
        let (sql, args) = Query::select()
            .columns(["position", "record_version", "payload"])
            .from("machines_usage_changes")
            .and_where(Expr::col("position").gt(start))
            .and_where(Expr::col("position").lte(tail))
            .order_by("position", Order::Asc)
            .limit(replay::sql_page_limit())
            .build_sqlx(PostgresQueryBuilder);
        let rows: Vec<StoredChange> = sqlx::query_as_with(AssertSqlSafe(sql), args)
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

/// Read PostgreSQL stream bounds and changes under the same snapshot.
async fn set_replay_snapshot(tx: &mut PgTransaction<'_>) -> sqlx::Result<()> {
    // ast-grep-ignore: owner-handwritten-query
    sqlx::query("set transaction isolation level repeatable read read only")
        .execute(&mut **tx)
        .await?;
    Ok(())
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
