use prism3d_contracts::machines::materials_v1::{Cursor, History, ReadError, VERSION};
use sea_query::{Expr, ExprTrait, OnConflict, PostgresQueryBuilder, Query};
use sea_query_sqlx::SqlxBinder;
use sqlx::{AssertSqlSafe, PgExecutor};
use uuid::Uuid;

use crate::history::Change;

const CHECKPOINTS: &str = "filament_machines_checkpoints";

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
    let (sql, args) = Query::select()
        .columns(["source", "generation", "position"])
        .from(CHECKPOINTS)
        .and_where(Expr::col("feed").eq(feed))
        .build_sqlx(PostgresQueryBuilder);
    let row: Option<(Uuid, Uuid, i64)> = sqlx::query_as_with(AssertSqlSafe(sql), args)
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
    let position = i64::try_from(cursor.position).map_err(invalid_position)?;
    let (sql, args) = Query::insert()
        .into_table(CHECKPOINTS)
        .columns(["feed", "source", "generation", "position"])
        .values([
            Expr::val(feed),
            Expr::val(Uuid::from(cursor.history.source)),
            Expr::val(Uuid::from(cursor.history.generation)),
            Expr::val(position),
        ])
        .expect("each checkpoint column has one value")
        .on_conflict(
            OnConflict::column("feed")
                .update_column("position")
                .to_owned(),
        )
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

fn invalid_position(error: std::num::TryFromIntError) -> sqlx::Error {
    sqlx::Error::Protocol(error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cursor() -> Cursor {
        Cursor {
            history: History {
                source: Uuid::new_v4().into(),
                generation: Uuid::new_v4().into(),
            },
            version: VERSION,
            position: 3,
        }
    }

    #[test]
    fn a_page_cannot_jump_or_change_its_source_or_generation() {
        let current = cursor();
        assert!(validate(None, current, 3).is_ok());
        assert!(validate(Some(current), current, 0).is_ok());
        assert!(matches!(
            validate(Some(current), cursor(), 0),
            Err(ReadError::DifferentHistory)
        ));
        for next in [2, 4, 6] {
            assert!(matches!(
                validate(
                    Some(current),
                    Cursor {
                        position: next,
                        ..current
                    },
                    2
                ),
                Err(ReadError::InvalidHistory)
            ));
        }
        assert!(
            validate(
                Some(current),
                Cursor {
                    position: 5,
                    ..current
                },
                2
            )
            .is_ok()
        );
    }
}
