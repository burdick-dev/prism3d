use sqlx::PgConnection;
use uuid::Uuid;

use super::Edit;

/// Keep the revision and duration current through insertion, including when a
/// previous render replaces the original rather than saving a new clip.
pub(super) async fn lock_clip(
    db: &mut PgConnection,
    clip: Uuid,
) -> sqlx::Result<Option<(Uuid, bool, Option<f64>)>> {
    sqlx::query_as(
        "select revision, state = 'ready', duration from timelapses where id = $1 for update",
    )
    .bind(clip)
    .fetch_optional(db)
    .await
}

pub(super) async fn queue(db: &mut PgConnection, clip: Uuid, edit: &Edit) -> sqlx::Result<bool> {
    // A retry gets a fresh id and defaults. A stale cancel must not affect it.
    sqlx::query("delete from timelapse_renders where clip_id = $1 and state = 'failed'")
        .bind(clip)
        .execute(&mut *db)
        .await?;
    let inserted = sqlx::query(
        "insert into timelapse_renders
            (clip_id, state, start_seconds, end_seconds, speed, volume, replace_original, music)
         values ($1, 'queued', $2, $3, $4, $5, $6, $7)
         on conflict (clip_id) do nothing",
    )
    .bind(clip)
    .bind(edit.start)
    .bind(edit.end)
    .bind(edit.speed)
    .bind(edit.volume)
    .bind(edit.replace)
    .bind(edit.music.as_deref())
    .execute(db)
    .await?;
    Ok(inserted.rows_affected() != 0)
}

pub(super) async fn cancel(db: &mut PgConnection, clip: Uuid, render: Uuid) -> sqlx::Result<bool> {
    let deleted = sqlx::query(
        "delete from timelapse_renders
         where clip_id = $1 and id = $2 and state in ('queued', 'running')",
    )
    .bind(clip)
    .bind(render)
    .execute(db)
    .await?;
    Ok(deleted.rows_affected() != 0)
}
