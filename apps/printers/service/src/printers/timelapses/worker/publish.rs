use sea_query::{BinOper, CaseStatement, Expr, ExprTrait, LockType, PostgresQueryBuilder, Query};
use sea_query_sqlx::SqlxBinder;
use sqlx::{AssertSqlSafe, PgConnection, PgPool};
use uuid::Uuid;

use super::Movie;
use crate::postgres::uuid;

#[cfg(test)]
mod tests;

pub(super) async fn original(
    pool: &PgPool,
    id: Uuid,
    result: Result<Movie, &'static str>,
) -> sqlx::Result<()> {
    let mut tx = pool.begin().await?;
    match result {
        Ok(movie) => {
            let (sql, args) = Query::update()
                .table("timelapses")
                .value("state", "ready")
                .value("video", movie.bytes)
                .value("duration", movie.duration)
                .value("frame_bytes", 0_i64)
                .value("baseline", None::<serde_json::Value>)
                .value("selected_file", None::<serde_json::Value>)
                .value("error", None::<String>)
                .and_where(Expr::col("id").eq(id))
                .and_where(Expr::col("state").eq("processing"))
                .build_sqlx(PostgresQueryBuilder);
            sqlx::query_with(AssertSqlSafe(sql), args)
                .execute(&mut *tx)
                .await?;
            let (sql, args) = Query::delete()
                .from_table("timelapse_frames")
                .and_where(Expr::col("clip_id").eq(id))
                .build_sqlx(PostgresQueryBuilder);
            sqlx::query_with(AssertSqlSafe(sql), args)
                .execute(&mut *tx)
                .await?;
        }
        Err(message) => {
            // Keep failed encoder inputs. A changed file, however, must be
            // re-listed and explicitly reviewed, never silently substituted.
            let changed = message == "recording_changed";
            let (sql, args) = Query::update()
                .table("timelapses")
                .value("state", "failed")
                .value("error", message)
                .value(
                    "selected_file",
                    CaseStatement::new()
                        .case(Expr::val(changed), None::<serde_json::Value>)
                        .finally(Expr::col("selected_file")),
                )
                .value(
                    "confirmed_end",
                    Expr::col("confirmed_end").and(Expr::val(!changed)),
                )
                .and_where(Expr::col("id").eq(id))
                .and_where(Expr::col("state").eq("processing"))
                .build_sqlx(PostgresQueryBuilder);
            sqlx::query_with(AssertSqlSafe(sql), args)
                .execute(&mut *tx)
                .await?;
        }
    }
    tx.commit().await
}

pub(super) async fn edit(
    pool: &PgPool,
    clip: Uuid,
    id: Uuid,
    replace: bool,
    result: Result<Movie, &'static str>,
) -> sqlx::Result<()> {
    let movie = match result {
        Ok(movie) => movie,
        Err(message) => {
            let (sql, args) = Query::update()
                .table("timelapse_renders")
                .value("state", "failed")
                .value("error", message)
                .value("music", None::<Vec<u8>>)
                .and_where(Expr::col("id").eq(id))
                .build_sqlx(PostgresQueryBuilder);
            sqlx::query_with(AssertSqlSafe(sql), args)
                .execute(pool)
                .await?;
            return Ok(());
        }
    };
    let mut tx = pool.begin().await?;
    let (sql, args) = Query::select()
        .column("id")
        .from("timelapses")
        .and_where(Expr::col("id").eq(clip))
        .lock(LockType::Update)
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut *tx)
        .await?;
    let (sql, args) = Query::delete()
        .from_table("timelapse_renders")
        .and_where(Expr::col("id").eq(id))
        .and_where(Expr::col("clip_id").eq(clip))
        .and_where(Expr::col("state").eq("running"))
        .build_sqlx(PostgresQueryBuilder);
    let removed = sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut *tx)
        .await?;
    if removed.rows_affected() == 0 {
        // Cancellation won the race with the encoder, or a new edit replaced it.
        return Ok(());
    }
    if replace {
        replace_clip(&mut tx, clip, movie).await?;
    } else {
        copy_clip(&mut tx, clip, movie).await?;
    }
    tx.commit().await
}

async fn replace_clip(db: &mut PgConnection, clip: Uuid, movie: Movie) -> sqlx::Result<()> {
    let (sql, args) = Query::update()
        .table("timelapses")
        .value("video", movie.bytes)
        .value("duration", movie.duration)
        .value("kind", "edited")
        .value("revision", uuid())
        .and_where(Expr::col("id").eq(clip))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(db)
        .await?;
    Ok(())
}

async fn copy_clip(db: &mut PgConnection, clip: Uuid, movie: Movie) -> sqlx::Result<()> {
    let source = Query::select()
        .columns(["job_id", "printer_id", "printer_name"])
        .expr(Expr::col("name").binary(BinOper::Custom("||"), " · Edit"))
        .expr("edited")
        .expr("ready")
        .column("layers")
        .expr(movie.bytes)
        .expr(movie.duration)
        .column("incomplete")
        .from("timelapses")
        .and_where(Expr::col("id").eq(clip))
        .take();
    let (sql, args) = Query::insert()
        .into_table("timelapses")
        .columns([
            "job_id",
            "printer_id",
            "printer_name",
            "name",
            "kind",
            "state",
            "layers",
            "video",
            "duration",
            "incomplete",
        ])
        .select_from(source)
        .expect("the edit query selects each timelapse column")
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(db)
        .await?;
    Ok(())
}
