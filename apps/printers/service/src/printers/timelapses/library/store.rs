//! Keep the library projection separate from the worker's private inputs and video.
use sea_query::{
    CaseStatement, Expr, ExprTrait, Func, JoinType, LockType, Order, Query,
    extension::postgres::PgFunc,
};
use uuid::Uuid;

use super::super::{dialect, json};
use super::Library;
use crate::database::{Engine, Pool, Transaction, expressions, query_pool, query_tx};
use crate::printers::Protocol;

#[cfg(test)]
mod tests;

pub(super) async fn library(pool: &Pool) -> sqlx::Result<Library> {
    let printer_list = Query::select()
        .columns(["id", "name"])
        .expr_as(Expr::col("protocol").eq(Protocol::Bambu.as_str()), "bambu")
        .expr_as(Expr::col("timelapse_mode"), "mode")
        .from("printers")
        .and_where(Expr::col("address").is_not_null())
        .order_by("name", Order::Asc)
        .order_by("id", Order::Asc)
        .take();
    let printers = query_pool!(pool, printer_list, query_as_with, fetch_all)?;
    let engine = pool.engine();
    let clip_list = Query::select()
        .columns(
            [
                "id",
                "revision",
                "incomplete",
                "printer_id",
                "printer_name",
                "name",
                "kind",
                "layers",
                "duration",
                "state",
                "error",
            ]
            .map(|column| ("t", column)),
        )
        .expr_as(
            expressions::epoch(engine, Expr::col(("t", "created_at"))),
            "created_at",
        )
        .expr_as(review_choices(engine), "choices")
        .expr_as(render_status(engine), "render")
        .from_as("timelapses", "t")
        .join_as(
            JoinType::LeftJoin,
            "timelapse_renders",
            "r",
            Expr::col(("r", "clip_id")).equals(("t", "id")),
        )
        .order_by(("t", "created_at"), Order::Desc)
        .order_by(("t", "id"), Order::Desc)
        .take();
    let clips = query_pool!(pool, clip_list, query_as_with, fetch_all)?;
    Ok(Library { printers, clips })
}

fn review_choices(engine: Engine) -> Expr {
    let projected = json_object(engine).args(["id", "name"].into_iter().flat_map(|field| {
        [
            Expr::val(field),
            dialect::choice_text(engine, "choice", field),
        ]
    }));
    let projection = match engine {
        Engine::Postgres => projected,
        Engine::Sqlite => Func::cust("json_group_array").arg(projected),
    };
    let choices = Query::select()
        .expr(projection)
        .from_function(
            Func::cust(dialect::choice_entries(engine)).arg(Expr::col(("t", "choices"))),
            "choice",
        )
        .and_where(Expr::col(("t", "state")).eq("review"))
        .take();
    // Neither aggregation returns NULL when the clip is outside review.
    match engine {
        Engine::Postgres => Expr::cust_with_expr("to_jsonb(ARRAY $1)", Expr::from(choices)),
        Engine::Sqlite => Expr::from(choices),
    }
}

fn json_object(engine: Engine) -> sea_query::FunctionCall {
    Func::cust(match engine {
        Engine::Postgres => "jsonb_build_object",
        Engine::Sqlite => "json_object",
    })
}

fn render_status(engine: Engine) -> CaseStatement {
    let id = Expr::col(("r", "id"));
    let uuid = match engine {
        Engine::Postgres => id,
        // JSON has no BLOB type. Expose the same canonical UUID string as PG.
        Engine::Sqlite => Expr::cust_with_expr(
            "(select lower(substr(h, 1, 8) || '-' || substr(h, 9, 4) || '-' ||
              substr(h, 13, 4) || '-' || substr(h, 17, 4) || '-' ||
              substr(h, 21)) from (select hex(?) as h))",
            id,
        ),
    };
    CaseStatement::new().case(
        Expr::col(("r", "id")).is_not_null(),
        json_object(engine).args(
            [Expr::val("id"), uuid].into_iter().chain(
                ["progress", "state", "error"]
                    .into_iter()
                    .flat_map(|column| [Expr::val(column), Expr::col(("r", column))]),
            ),
        ),
    )
}

pub(super) async fn lock_printers(
    tx: &mut Transaction<'_>,
    ids: &[Uuid],
) -> sqlx::Result<Vec<(Uuid, bool, String)>> {
    let id = Expr::col("id");
    let selected = match tx.engine() {
        Engine::Postgres => id.eq(PgFunc::any(Expr::val(ids.to_vec()))),
        Engine::Sqlite => id.in_subquery(
            Query::select()
                .expr(Func::cust("unhex").args([Expr::col(("input", "value")), Expr::val("-")]))
                .from_function(Func::cust("json_each").arg(json(ids)?), "input")
                .take(),
        ),
    };
    let stmt = Query::select()
        .column("id")
        .expr(Expr::col("protocol").eq(Protocol::Bambu.as_str()))
        .column("timelapse_mode")
        .from("printers")
        .and_where(selected)
        .and_where(Expr::col("address").is_not_null())
        .order_by("id", Order::Asc)
        .lock(LockType::Update)
        .take();
    query_tx!(tx, stmt, query_as_with, fetch_all)
}

pub(super) async fn save(
    tx: &mut Transaction<'_>,
    ids: &[Uuid],
    modes: &[String],
) -> sqlx::Result<()> {
    if let Transaction::Postgres(tx) = tx {
        return save_postgres(tx, ids, modes).await;
    }
    // The same writer reservation protects the whole validated batch.
    for (id, mode) in ids.iter().zip(modes) {
        let stmt = Query::update()
            .table("printers")
            .value("timelapse_mode", mode.as_str())
            .and_where(Expr::col("id").eq(*id))
            .take();
        query_tx!(tx, stmt, query_with, execute)?;
    }
    Ok(())
}

async fn save_postgres(
    db: &mut sqlx::PgConnection,
    ids: &[Uuid],
    modes: &[String],
) -> sqlx::Result<()> {
    // PostgreSQL's multi-array unnest pairs each locked printer with its mode
    // in one update, without a parameter or a new statement per printer.
    // ast-grep-ignore: owner-handwritten-query
    sqlx::query(
        "update printers p set timelapse_mode = input.mode
         from unnest($1::uuid[], $2::text[]) as input(id, mode)
         where p.id = input.id",
    )
    .bind(ids)
    .bind(modes)
    .execute(db)
    .await?;
    Ok(())
}

pub(super) enum Removal {
    Missing,
    Busy,
    Deleted,
}

pub(super) async fn remove(mut tx: Transaction<'_>, id: Uuid) -> sqlx::Result<Removal> {
    let clip = Query::select()
        .expr(Expr::col("state").is_in(["capturing", "processing"]))
        .from("timelapses")
        .and_where(Expr::col("id").eq(id))
        .lock(LockType::Update)
        .take();
    let busy: Option<bool> = query_tx!(&mut tx, clip, query_scalar_with, fetch_optional)?;
    let Some(busy) = busy else {
        return Ok(Removal::Missing);
    };
    // A render may have been queued while waiting for the clip lock.
    // Check in a new statement, locking even a failed render against retries.
    let render = Query::select()
        .expr(Expr::col("state").is_in(["queued", "running"]))
        .from("timelapse_renders")
        .and_where(Expr::col("clip_id").eq(id))
        .lock(LockType::Update)
        .take();
    let rendering: Option<bool> = query_tx!(&mut tx, render, query_scalar_with, fetch_optional)?;
    if busy || rendering == Some(true) {
        return Ok(Removal::Busy);
    }
    let delete = Query::delete()
        .from_table("timelapses")
        .and_where(Expr::col("id").eq(id))
        .take();
    query_tx!(&mut tx, delete, query_with, execute)?;
    tx.commit().await?;
    Ok(Removal::Deleted)
}
