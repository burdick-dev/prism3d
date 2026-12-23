use prism3d_contracts::machines::materials_v1::{Cursor, History, ReadError, VERSION};
use sqlx::PgExecutor;
use uuid::Uuid;

use crate::history::Change;

pub(super) fn validate(after: Option<Cursor>, next: Cursor, len: usize) -> Result<(), ReadError> {
    if let Some(after) = after
        && after.history != next.history
    {
        return Err(ReadError::DifferentHistory);
    }
    let start = after.map_or(0, |cursor| cursor.position);
    if next.version != VERSION || next.position.checked_sub(start) != u64::try_from(len).ok() {
        return Err(ReadError::InvalidHistory);
    }
    Ok(())
}

pub(super) async fn read(
    db: impl PgExecutor<'_>,
    feed: &str,
) -> Result<Option<Cursor>, sqlx::Error> {
    let row: Option<(Uuid, Uuid, i64)> = sqlx::query_as(
        "select source, generation, position from filament_machines_checkpoints where feed = $1",
    )
    .bind(feed)
    .fetch_optional(db)
    .await?;
    row.map(|(source, generation, position)| {
        Ok(Cursor {
            version: VERSION,
            history: History {
                source: source.into(),
                generation: generation.into(),
            },
            position: u64::try_from(position).map_err(invalid_position)?,
        })
    })
    .transpose()
}

pub(super) async fn save(
    tx: &mut Change<'_>,
    feed: &str,
    cursor: Cursor,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "insert into filament_machines_checkpoints (feed, source, generation, position)
         values ($1, $2, $3, $4)
         on conflict (feed) do update set position = excluded.position",
    )
    .bind(feed)
    .bind(Uuid::from(cursor.history.source))
    .bind(Uuid::from(cursor.history.generation))
    .bind(i64::try_from(cursor.position).map_err(invalid_position)?)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

fn invalid_position(error: std::num::TryFromIntError) -> sqlx::Error {
    sqlx::Error::Protocol(error.to_string())
}
