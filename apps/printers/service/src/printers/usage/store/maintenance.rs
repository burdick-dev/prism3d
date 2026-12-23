use std::num::NonZeroU64;

use chrono::{DateTime, Utc};
use prism3d_contracts::machines::usage_v1::{History, ReadError};
use prism3d_contracts::recovery_v1::{RecoveryWindow, Retention};
use uuid::Uuid;

use super::{UsageFeed, unavailable};

/// One maintenance pass bounds the number of old rows it deletes while
/// holding the stream lock shared with publishers.
const PRUNE_BATCH: i64 = 4096;

impl UsageFeed {
    /// Records verified post-commit visibility and prunes an eligible prefix
    /// under the release's agreed retention policy.
    ///
    /// # Errors
    /// Rolls back if the store cannot establish a consistent retention window.
    pub async fn maintain_history(&self, policy: RecoveryWindow) -> sqlx::Result<()> {
        let mut tx = self.pool.begin().await?;
        let (floor, tail): (i64, i64) = sqlx::query_as(
            "select floor, tail from machines_usage_stream where singleton for update",
        )
        .fetch_one(&mut *tx)
        .await?;
        let now: DateTime<Utc> = sqlx::query_scalar("select clock_timestamp()")
            .fetch_one(&mut *tx)
            .await?;
        sqlx::query(
            "update machines_usage_changes set first_visible_at = $1
             where first_visible_at is null and position <= $2",
        )
        .bind(now)
        .bind(tail)
        .execute(&mut *tx)
        .await?;
        let rows: Vec<(i64, DateTime<Utc>)> = sqlx::query_as(
            "select position, first_visible_at from machines_usage_changes
             where position > $1 and position <= $2 order by position limit $3",
        )
        .bind(floor)
        .bind(tail)
        .bind(PRUNE_BATCH)
        .fetch_all(&mut *tx)
        .await?;
        let next = safe_floor(policy, now, floor, tail, rows)?;
        if next > floor {
            sqlx::query("delete from machines_usage_changes where position <= $1")
                .bind(next)
                .execute(&mut *tx)
                .await?;
            sqlx::query("update machines_usage_stream set floor = $1 where singleton")
                .bind(next)
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await
    }

    /// Rotates an externally verified restored history before starting its
    /// readers or writers. An ordinary process restart must not call this.
    ///
    /// # Errors
    /// Rejects an unavailable store or a source/generation other than the
    /// restored one the caller verified independently of that store.
    pub async fn fence_restored_history(&self, restored: History) -> Result<History, ReadError> {
        let generation = Uuid::new_v4();
        let changed = sqlx::query(
            "update machines_usage_stream set generation = $3
             where singleton and source = $1 and generation = $2",
        )
        .bind(Uuid::from(restored.source))
        .bind(Uuid::from(restored.generation))
        .bind(generation)
        .execute(&self.pool)
        .await
        .map_err(unavailable)?;
        if changed.rows_affected() == 0 {
            return Err(ReadError::DifferentHistory);
        }
        Ok(History {
            generation: generation.into(),
            ..restored
        })
    }
}

fn safe_floor(
    policy: RecoveryWindow,
    now: DateTime<Utc>,
    floor: i64,
    tail: i64,
    rows: Vec<(i64, DateTime<Utc>)>,
) -> sqlx::Result<i64> {
    let committed_tail =
        u64::try_from(tail).map_err(|error| sqlx::Error::Protocol(error.to_string()))?;
    let expected = (tail - floor).min(PRUNE_BATCH);
    if i64::try_from(rows.len()) != Ok(expected) {
        return Err(sqlx::Error::Protocol(
            "incomplete retained usage prefix".into(),
        ));
    }
    let mut next = floor;
    for (index, (position, first_visible)) in rows.into_iter().enumerate() {
        // The batch limit is far below the signed position range.
        let offset = i64::try_from(index + 1).map_err(|e| sqlx::Error::Protocol(e.to_string()))?;
        if floor.checked_add(offset) != Some(position) {
            return Err(sqlx::Error::Protocol(
                "nonconsecutive retained usage prefix".into(),
            ));
        }
        let id =
            NonZeroU64::try_from(u64::try_from(position).map_err(protocol)?).map_err(protocol)?;
        let retention = policy
            .retention(id, first_visible, committed_tail, now)
            .map_err(protocol)?;
        if retention == Retention::Keep {
            break;
        }
        next = position;
    }
    Ok(next)
}

fn protocol(error: impl std::fmt::Display) -> sqlx::Error {
    sqlx::Error::Protocol(error.to_string())
}
