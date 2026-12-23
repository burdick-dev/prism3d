//! Private encoding and commit-ordered replay of material evidence.

use std::num::{NonZeroU32, NonZeroU64};

use prism3d_contracts::machines::materials_v1::{
    AmsDryingInterval, ChangePage, CommittedChange, Cursor, DryingState, History, MaterialFact,
    Occupancy, OccupancyRevision, ReadError, ReplayWindow, VERSION,
};
use prism3d_contracts::machines::{Position, ReportedTag};
use prism3d_contracts::recovery_v1::{RecoveryWindow, Retention};
use serde::{Deserialize, Serialize};
use sqlx::types::Json;
use sqlx::types::chrono::{DateTime, Utc};
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use crate::printers::replay;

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
    sqlx::query("select tail from machine_material_stream where singleton for update")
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
    let rows: Vec<(i64, i16, serde_json::Value)> = sqlx::query_as(
        "select position, record_version, fact from machine_material_changes
         where position > $1 order by position limit $2",
    )
    .bind(start)
    .bind(replay::sql_page_limit())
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
    let mut tx = pool
        .begin_with("begin isolation level repeatable read read only")
        .await
        .map_err(super::unavailable)?;
    let (source, generation, floor, tail): (Uuid, Uuid, i64, i64) = sqlx::query_as(
        "select source, generation, floor, tail from machine_material_stream where singleton",
    )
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
    let now: DateTime<Utc> = sqlx::query_scalar("select clock_timestamp()")
        .fetch_one(&mut *tx)
        .await?;
    sqlx::query(
        "update machine_material_changes set first_seen_committed_at = $1
                 where first_seen_committed_at is null",
    )
    .bind(now)
    .execute(&mut *tx)
    .await?;
    let (floor, tail): (i64, i64) =
        sqlx::query_as("select floor, tail from machine_material_stream where singleton")
            .fetch_one(&mut *tx)
            .await?;
    let positions: Vec<(i64, DateTime<Utc>)> = sqlx::query_as(
        "select position, first_seen_committed_at from machine_material_changes
         order by position limit 8192",
    )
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
        sqlx::query("delete from machine_material_changes where position <= $1")
            .bind(through)
            .execute(&mut *tx)
            .await?;
        sqlx::query("update machine_material_stream set floor = $1 where singleton")
            .bind(through)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await
}
