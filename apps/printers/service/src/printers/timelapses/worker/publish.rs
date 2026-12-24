use sea_query::{BinOper, CaseStatement, Expr, ExprTrait, LockType, Query};
use uuid::Uuid;

use super::Movie;
use crate::database::{Pool, Transaction, expressions, query_pool, query_tx};

#[cfg(test)]
mod tests;

pub(super) async fn original(
    pool: &Pool,
    id: Uuid,
    result: Result<Movie, &'static str>,
) -> sqlx::Result<()> {
    let mut tx = pool.begin().await?;
    match result {
        Ok(movie) => {
            let update = Query::update()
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
                .take();
            query_tx!(&mut tx, update, query_with, execute)?;
            let delete = Query::delete()
                .from_table("timelapse_frames")
                .and_where(Expr::col("clip_id").eq(id))
                .take();
            query_tx!(&mut tx, delete, query_with, execute)?;
        }
        Err(message) => {
            // Keep failed encoder inputs. A changed file, however, must be
            // re-listed and explicitly reviewed, never silently substituted.
            let changed = message == "recording_changed";
            let update = Query::update()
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
                .take();
            query_tx!(&mut tx, update, query_with, execute)?;
        }
    }
    tx.commit().await
}

pub(super) async fn edit(
    pool: &Pool,
    clip: Uuid,
    id: Uuid,
    replace: bool,
    result: Result<Movie, &'static str>,
) -> sqlx::Result<()> {
    let movie = match result {
        Ok(movie) => movie,
        Err(message) => {
            let stmt = Query::update()
                .table("timelapse_renders")
                .value("state", "failed")
                .value("error", message)
                .value("music", None::<Vec<u8>>)
                .and_where(Expr::col("id").eq(id))
                .take();
            query_pool!(pool, stmt, query_with, execute)?;
            return Ok(());
        }
    };
    let mut tx = pool.begin().await?;
    let lock = Query::select()
        .column("id")
        .from("timelapses")
        .and_where(Expr::col("id").eq(clip))
        .lock(LockType::Update)
        .take();
    query_tx!(&mut tx, lock, query_with, execute)?;
    let delete = Query::delete()
        .from_table("timelapse_renders")
        .and_where(Expr::col("id").eq(id))
        .and_where(Expr::col("clip_id").eq(clip))
        .and_where(Expr::col("state").eq("running"))
        .take();
    let removed = query_tx!(&mut tx, delete, query_with, execute)?;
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

async fn replace_clip(tx: &mut Transaction<'_>, clip: Uuid, movie: Movie) -> sqlx::Result<()> {
    let stmt = Query::update()
        .table("timelapses")
        .value("video", movie.bytes)
        .value("duration", movie.duration)
        .value("kind", "edited")
        .value("revision", expressions::uuid(tx.engine()))
        .and_where(Expr::col("id").eq(clip))
        .take();
    query_tx!(tx, stmt, query_with, execute)?;
    Ok(())
}

async fn copy_clip(tx: &mut Transaction<'_>, clip: Uuid, movie: Movie) -> sqlx::Result<()> {
    let source = Query::select()
        .columns(["job_id", "printer_id", "printer_name"])
        .expr(Expr::col("name").binary(BinOper::Custom("||"), " · Edit"))
        .expr("edited")
        .expr("ready")
        .column("layers")
        .expr(movie.bytes)
        .expr(movie.duration)
        .column("incomplete")
        .expr(tx.now())
        .expr(tx.now())
        .from("timelapses")
        .and_where(Expr::col("id").eq(clip))
        .take();
    let stmt = Query::insert()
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
            "created_at",
            "available_at",
        ])
        .select_from(source)
        .expect("the edit query selects each timelapse column")
        .take();
    query_tx!(tx, stmt, query_with, execute)?;
    Ok(())
}
