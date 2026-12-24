//! Private encoding and commit-ordered replay of material evidence.

use std::num::{NonZeroU32, NonZeroU64};

use prism3d_contracts::machines::materials_v1::{
    AmsDryingInterval, ChangePage, CommittedChange, Cursor, DryingState, History, MaterialFact,
    Occupancy, OccupancyRevision, ReadError, ReplayWindow, VERSION,
};
use prism3d_contracts::machines::{Position, ReportedTag};
use prism3d_contracts::recovery_v1::{RecoveryWindow, Retention};
use sea_query::{Expr, ExprTrait, Func, LockType, Order, PostgresQueryBuilder, Query};
use sea_query_sqlx::SqlxBinder;
use serde::{Deserialize, Serialize};
use sqlx::types::Json;
use sqlx::types::chrono::{DateTime, Utc};
use sqlx::{AssertSqlSafe, PgConnection, PgPool};
use uuid::Uuid;

use crate::printers::replay;

pub(super) const STREAM: &str = "machine_material_stream";
const CHANGES: &str = "machine_material_changes";

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(in crate::printers) struct Location {
    pub machine: Uuid,
    pub holder: String,
    pub serial: Option<String>,
    pub slot: i32,
}

impl Location {
    fn position(&self) -> Result<Position, ReadError> {
        Ok(Position {
            holder: self
                .holder
                .as_str()
                .try_into()
                .map_err(replay::invalid("material holder"))?,
            unit_serial: self
                .serial
                .as_deref()
                .map(TryInto::try_into)
                .transpose()
                .map_err(replay::invalid("material AMS serial"))?,
            slot: u32::try_from(self.slot)
                .ok()
                .and_then(NonZeroU32::new)
                .ok_or(ReadError::InvalidHistory)?,
        })
    }
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(in crate::printers) enum Presence {
    Detached,
    Unreported,
    Empty,
    Loaded(Option<(String, String)>),
}

impl From<Presence> for Occupancy {
    fn from(presence: Presence) -> Self {
        match presence {
            Presence::Detached => Self::Detached,
            Presence::Unreported => Self::Unreported,
            Presence::Empty => Self::Empty,
            Presence::Loaded(tag) => Self::Loaded {
                tag: tag.map(reported_tag),
            },
        }
    }
}

fn reported_tag((kind, value): (String, String)) -> ReportedTag {
    ReportedTag { kind, value }
}

#[derive(Serialize, Deserialize)]
pub(in crate::printers) enum Fact {
    Occupancy {
        id: Uuid,
        location: Location,
        observed_at: DateTime<Utc>,
        presence: Presence,
    },
    Drying {
        id: Uuid,
        revision: i64,
        run: Uuid,
        location: Location,
        unit_name: String,
        tag: Option<(String, String)>,
        present_from: DateTime<Utc>,
        present_until: Option<DateTime<Utc>>,
        uncertain: bool,
        target: Option<i32>,
    },
}

impl TryFrom<Fact> for MaterialFact {
    type Error = ReadError;

    fn try_from(fact: Fact) -> Result<Self, Self::Error> {
        match fact {
            Fact::Occupancy {
                id,
                location,
                observed_at,
                presence,
            } => Ok(Self::Occupancy(OccupancyRevision {
                id: id.into(),
                revision: NonZeroU64::MIN,
                machine: location.machine.into(),
                position: location.position()?,
                observed_at,
                state: presence.into(),
            })),
            Fact::Drying {
                id,
                revision,
                run,
                location,
                unit_name,
                tag,
                present_from,
                present_until,
                uncertain,
                target,
            } => {
                let state = match present_until {
                    Some(at) if at < present_from => return Err(ReadError::InvalidHistory),
                    Some(at) if uncertain => DryingState::UncertainAfter(at),
                    Some(at) => DryingState::EndedAt(at),
                    None if uncertain => return Err(ReadError::InvalidHistory),
                    None => DryingState::Open,
                };
                let revision = u64::try_from(revision)
                    .ok()
                    .and_then(NonZeroU64::new)
                    .ok_or(ReadError::InvalidHistory)?;
                let target_celsius = target
                    .map(|value| {
                        u32::try_from(value)
                            .ok()
                            .and_then(|v| v.try_into().ok())
                            .ok_or(ReadError::InvalidHistory)
                    })
                    .transpose()?;
                Ok(Self::AmsDrying(AmsDryingInterval {
                    id: id.into(),
                    revision,
                    run: run.into(),
                    machine: location.machine.into(),
                    position: location.position()?,
                    unit_name,
                    tag: tag.map(reported_tag),
                    present_from,
                    state,
                    target_celsius,
                }))
            }
        }
    }
}

pub(in crate::printers) async fn lock_stream(db: &mut PgConnection) -> sqlx::Result<()> {
    let (sql, args) = Query::select()
        .column("tail")
        .from(STREAM)
        .and_where(Expr::col("singleton"))
        .lock(LockType::Update)
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .fetch_one(db)
        .await?;
    Ok(())
}

pub(in crate::printers) async fn append(
    db: &mut PgConnection,
    facts: Vec<Fact>,
) -> sqlx::Result<()> {
    if facts.is_empty() {
        return Ok(());
    }
    let facts: Vec<_> = facts.into_iter().map(Json).collect();
    // The data-modifying CTE assigns exactly one contiguous position per typed JSON array
    // element, in array order, without a separate tail update or read.
    // ast-grep-ignore: owner-handwritten-query
    sqlx::query(
        "with advanced as (
             update machine_material_stream set tail = tail + cardinality($1::jsonb[])
             where singleton returning tail - cardinality($1::jsonb[]) as previous
         )
         insert into machine_material_changes (position, fact)
         select previous + n, fact from advanced cross join unnest($1::jsonb[])
             with ordinality as input(fact, n)",
    )
    .bind(facts)
    .execute(db)
    .await?;
    Ok(())
}

async fn rows(
    db: &mut PgConnection,
    window: ReplayWindow,
    after: Option<Cursor>,
) -> Result<Vec<CommittedChange>, ReadError> {
    let start = window.resume_after(after)?;
    let start = i64::try_from(start).map_err(replay::invalid("material resume position"))?;
    let (sql, args) = Query::select()
        .columns(["position", "record_version", "fact"])
        .from(CHANGES)
        .and_where(Expr::col("position").gt(start))
        .order_by("position", Order::Asc)
        .limit(replay::sql_page_limit())
        .build_sqlx(PostgresQueryBuilder);
    let rows: Vec<(i64, i16, serde_json::Value)> = sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_all(db)
        .await
        .map_err(super::unavailable)?;
    rows.into_iter()
        .map(|(position, version, fact)| {
            let record_version =
                u16::try_from(version).map_err(replay::invalid("material record version"))?;
            if record_version != VERSION {
                return Err(ReadError::UnsupportedRecordVersion(record_version));
            }
            let fact: Fact = replay::decode("material fact", fact)?;
            Ok(CommittedChange {
                position: u64::try_from(position).map_err(replay::invalid("material position"))?,
                record_version,
                fact: fact.try_into()?,
            })
        })
        .collect()
}

pub(super) async fn read(pool: &PgPool, after: Option<Cursor>) -> Result<ChangePage, ReadError> {
    let mut tx = super::read_snapshot(pool)
        .await
        .map_err(super::unavailable)?;
    let (sql, args) = Query::select()
        .columns(["source", "generation", "floor", "tail"])
        .from(STREAM)
        .and_where(Expr::col("singleton"))
        .build_sqlx(PostgresQueryBuilder);
    let (source, generation, floor, tail): (Uuid, Uuid, i64, i64) =
        sqlx::query_as_with(AssertSqlSafe(sql), args)
            .fetch_one(&mut *tx)
            .await
            .map_err(super::unavailable)?;
    let window = ReplayWindow {
        history: History {
            source: source.into(),
            generation: generation.into(),
        },
        floor: u64::try_from(floor).map_err(replay::invalid("material floor"))?,
        tail: u64::try_from(tail).map_err(replay::invalid("material tail"))?,
    };
    let changes = rows(&mut tx, window, after).await?;
    let page = ChangePage::from_committed(window, after, changes)?;
    tx.commit().await.map_err(super::unavailable)?;
    Ok(page)
}

/// Postgres does not give this store a commit timestamp. Date a record no
/// earlier than the first time maintenance sees it already committed while
/// holding the tail lock. This never prunes evidence earlier than the policy.
pub(super) async fn maintain(pool: &PgPool, policy: RecoveryWindow) -> sqlx::Result<()> {
    let mut tx = pool.begin().await?;
    lock_stream(&mut tx).await?;
    // Unlike now(), clock_timestamp() is sampled after acquiring the stream lock.
    let (sql, args) = Query::select()
        .expr(Func::cust("clock_timestamp"))
        .build_sqlx(PostgresQueryBuilder);
    let now: DateTime<Utc> = sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_one(&mut *tx)
        .await?;
    let (sql, args) = Query::update()
        .table(CHANGES)
        .value("first_seen_committed_at", now)
        .and_where(Expr::col("first_seen_committed_at").is_null())
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut *tx)
        .await?;
    let (sql, args) = Query::select()
        .columns(["floor", "tail"])
        .from(STREAM)
        .and_where(Expr::col("singleton"))
        .build_sqlx(PostgresQueryBuilder);
    let (floor, tail): (i64, i64) = sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_one(&mut *tx)
        .await?;
    // Bound how many retained rows one pass examines while holding the stream lock.
    const RETENTION_BATCH: u64 = 8192;
    let (sql, args) = Query::select()
        .columns(["position", "first_seen_committed_at"])
        .from(CHANGES)
        .order_by("position", Order::Asc)
        .limit(RETENTION_BATCH)
        .build_sqlx(PostgresQueryBuilder);
    let positions: Vec<(i64, DateTime<Utc>)> = sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_all(&mut *tx)
        .await?;
    let tail = u64::try_from(tail).map_err(sqlx::Error::protocol)?;
    let mut through = floor;
    for (position, committed_at) in positions {
        if through.checked_add(1) != Some(position) {
            return Err(sqlx::Error::protocol("material history has a gap"));
        }
        let ordinal = u64::try_from(position)
            .ok()
            .and_then(NonZeroU64::new)
            .ok_or_else(|| sqlx::Error::protocol("invalid material position"))?;
        match policy
            .retention(ordinal, committed_at, tail, now)
            .map_err(sqlx::Error::protocol)?
        {
            Retention::Keep => break,
            Retention::Eligible => through = position,
        }
    }
    if through != floor {
        let (sql, args) = Query::delete()
            .from_table(CHANGES)
            .and_where(Expr::col("position").lte(through))
            .build_sqlx(PostgresQueryBuilder);
        sqlx::query_with(AssertSqlSafe(sql), args)
            .execute(&mut *tx)
            .await?;
        let (sql, args) = Query::update()
            .table(STREAM)
            .value("floor", through)
            .and_where(Expr::col("singleton"))
            .build_sqlx(PostgresQueryBuilder);
        sqlx::query_with(AssertSqlSafe(sql), args)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await
}
