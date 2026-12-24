use sea_query::{Expr, ExprTrait, LockType, OnConflict, PostgresQueryBuilder, Query};
use sea_query_sqlx::SqlxBinder;
use sqlx::{AssertSqlSafe, PgConnection};
use uuid::Uuid;

use super::Edit;

/// Keep the revision and duration current through insertion, including when a
/// previous render replaces the original rather than saving a new clip.
pub(super) async fn lock_clip(
    db: &mut PgConnection,
    clip: Uuid,
) -> sqlx::Result<Option<(Uuid, bool, Option<f64>)>> {
    let (sql, args) = Query::select()
        .column("revision")
        .expr(Expr::col("state").eq("ready"))
        .column("duration")
        .from("timelapses")
        .and_where(Expr::col("id").eq(clip))
        .lock(LockType::Update)
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_optional(db)
        .await
}

pub(super) async fn queue(db: &mut PgConnection, clip: Uuid, edit: Edit) -> sqlx::Result<bool> {
    // A retry gets a fresh id and defaults. A stale cancel must not affect it.
    let (sql, args) = Query::delete()
        .from_table("timelapse_renders")
        .and_where(Expr::col("clip_id").eq(clip))
        .and_where(Expr::col("state").eq("failed"))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut *db)
        .await?;
    let (sql, args) = Query::insert()
        .into_table("timelapse_renders")
        .columns([
            "clip_id",
            "state",
            "start_seconds",
            "end_seconds",
            "speed",
            "volume",
            "replace_original",
            "music",
        ])
        .values([
            Expr::val(clip),
            Expr::val("queued"),
            Expr::val(edit.start),
            Expr::val(edit.end),
            Expr::val(edit.speed),
            Expr::val(edit.volume),
            Expr::val(edit.replace),
            Expr::val(edit.music.map(Vec::from)),
        ])
        .expect("each render request column has one value")
        .on_conflict(OnConflict::column("clip_id").do_nothing().to_owned())
        .build_sqlx(PostgresQueryBuilder);
    let inserted = sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(db)
        .await?;
    Ok(inserted.rows_affected() != 0)
}

pub(super) async fn cancel(db: &mut PgConnection, clip: Uuid, render: Uuid) -> sqlx::Result<bool> {
    let (sql, args) = Query::delete()
        .from_table("timelapse_renders")
        .and_where(Expr::col("clip_id").eq(clip))
        .and_where(Expr::col("id").eq(render))
        .and_where(Expr::col("state").is_in(["queued", "running"]))
        .build_sqlx(PostgresQueryBuilder);
    let deleted = sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(db)
        .await?;
    Ok(deleted.rows_affected() != 0)
}
