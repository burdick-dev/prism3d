//! Index native recordings without issuing a print or camera command. Only
//! new, stable files are candidates. Never attach the newest file by guess.
mod match_files;
mod review;

use chrono::{TimeDelta, Utc};
use sea_query::{Expr, ExprTrait, Func, JoinType, Order, Query, UpdateStatement};
use sqlx::types::Json;
use uuid::Uuid;

use super::super::{Protocol, Sessions, bambu::timelapse, store};
use super::{dialect, empty_choices, json};
use crate::database::{Engine, Pool, now, query_pool};
use match_files::{Choice, Match, select};
use timelapse::Recording;

pub(super) use review::routes;

#[derive(sqlx::FromRow)]
struct Scan {
    id: Uuid,
    printer_id: Uuid,
    started: i64,
    ended: Option<i64>,
    next_start: Option<i64>,
    confirmed_end: bool,
    baseline: Option<Json<Vec<Recording>>>,
    choices: Json<Vec<Choice>>,
    attempts: i32,
}

const MISSING: &str = "No matching recording. Check that timelapse was enabled in the slicer.";
const REPLACED: &str = "The printer connection changed.";

async fn connection(
    pool: &Pool,
    clip: Uuid,
    printer: Uuid,
) -> Result<store::Connection, &'static str> {
    let saved = store::connection(pool, printer)
        .await
        .or(Err(REPLACED))?
        .filter(|c| c.protocol == Protocol::Bambu)
        .ok_or(REPLACED)?;
    let matching = Query::select()
        .expr(1)
        .from_as("timelapses", "t")
        .join_as(
            JoinType::InnerJoin,
            "jobs",
            "j",
            Expr::col(("j", "id")).equals(("t", "job_id")),
        )
        .and_where(Expr::col(("t", "id")).eq(clip))
        .and_where(Expr::col(("j", "printer_id")).eq(printer))
        .and_where(Expr::col(("j", "observed_binding")).eq(saved.revision))
        .and_where(Expr::col(("t", "kind")).eq("bambu"))
        .take();
    let stmt = Query::select().expr(Expr::exists(matching)).take();
    let valid: bool = query_pool!(pool, stmt, query_scalar_with, fetch_one).or(Err(REPLACED))?;
    if valid { Ok(saved) } else { Err(REPLACED) }
}

pub(super) async fn download(
    pool: &Pool,
    sessions: &Sessions,
    clip: Uuid,
    printer: Uuid,
    recording: &Recording,
) -> Result<Vec<u8>, &'static str> {
    let saved = connection(pool, clip, printer).await?;
    let bytes = timelapse::fetch(
        &saved,
        sessions.bambu_trust(),
        sessions.files_port(),
        recording,
    )
    .await?;
    connection(pool, clip, printer).await?;
    Ok(bytes)
}

/// Separate from video encoding so a long edit cannot prevent taking a
/// directory baseline at the beginning of the next observed Bambu print.
pub(super) async fn scan(pool: &Pool, sessions: &Sessions) -> sqlx::Result<bool> {
    let Some(row) = scan_candidate(pool).await? else {
        return Ok(false);
    };
    let files = match connection(pool, row.id, row.printer_id).await {
        Ok(saved) => timelapse::list(&saved, sessions.bambu_trust(), sessions.files_port()).await,
        Err(reason) => return fail(pool, row.id, reason).await,
    };
    match (row.ended, files) {
        (None, Ok(before)) => {
            let open = Query::select()
                .expr(1)
                .from("jobs")
                .and_where(Expr::col("id").eq(row.id))
                .and_where(Expr::col("ended_at").is_null())
                .take();
            let stmt = update_capture(row.id)
                .value("baseline", json(before)?)
                .value("attempts", 0)
                .and_where(Expr::exists(open))
                .take();
            query_pool!(pool, stmt, query_with, execute)?;
        }
        (Some(ended), Ok(after)) => {
            let result = select(&row, ended, after);
            apply(pool, &row, result).await?;
        }
        (_, Err(reason)) => {
            if row.ended.is_some() && row.attempts >= 5 {
                return fail(pool, row.id, reason).await;
            }
            postpone(pool, row.id, &[], 12, row.ended.is_some()).await?;
        }
    }
    Ok(true)
}

async fn scan_candidate(pool: &Pool) -> sqlx::Result<Option<Scan>> {
    let engine = pool.engine();
    let start = |at: Expr| dialect::floor_seconds(engine, at);
    let next = Query::select()
        .expr(start(Func::min(Expr::col(("n", "started_at"))).into()))
        .from_as("jobs", "n")
        .and_where(Expr::col(("n", "observed_printer_id")).equals(("t", "printer_id")))
        .and_where(Expr::col(("n", "started_at")).gt(Expr::col(("j", "started_at"))))
        .take();
    let ended = dialect::ceil_seconds(engine, Expr::col(("j", "ended_at")));
    let stmt = Query::select()
        .columns(
            [
                "id",
                "printer_id",
                "confirmed_end",
                "baseline",
                "choices",
                "attempts",
            ]
            .map(|column| ("t", column)),
        )
        .expr_as(start(Expr::col(("j", "started_at"))), "started")
        .expr_as(ended, "ended")
        .expr_as(Expr::from(next), "next_start")
        .from_as("timelapses", "t")
        .join_as(
            JoinType::InnerJoin,
            "jobs",
            "j",
            Expr::col(("j", "id")).equals(("t", "job_id")),
        )
        .and_where(Expr::col(("t", "state")).eq("capturing"))
        .and_where(Expr::col(("t", "kind")).eq("bambu"))
        .and_where(Expr::col(("t", "available_at")).lte(now(engine)))
        .and_where(
            Expr::col(("t", "baseline"))
                .is_null()
                .or(Expr::col(("j", "ended_at")).is_not_null()),
        )
        .order_by(("t", "available_at"), Order::Asc)
        .limit(1)
        .take();
    query_pool!(pool, stmt, query_as_with, fetch_optional)
}

fn update_capture(id: Uuid) -> UpdateStatement {
    Query::update()
        .table("timelapses")
        .and_where(Expr::col("id").eq(id))
        .and_where(Expr::col("state").eq("capturing"))
        .take()
}

async fn apply(pool: &Pool, row: &Scan, result: Match) -> sqlx::Result<()> {
    match result {
        Match::Wait(choices) if row.attempts < 8 => {
            postpone(pool, row.id, &choices, 5, true).await?;
        }
        Match::Wait(_) => {
            fail(pool, row.id, MISSING).await?;
        }
        Match::Review(choices) => {
            let stmt = update_capture(row.id)
                .value("state", "review")
                .value("choices", json(choices)?)
                .take();
            query_pool!(pool, stmt, query_with, execute)?;
        }
        Match::One(file) => {
            let stmt = update_capture(row.id)
                .value("state", "processing")
                .value("choices", empty_choices())
                .value("selected_file", json(file)?)
                .take();
            query_pool!(pool, stmt, query_with, execute)?;
        }
    }
    Ok(())
}

async fn postpone(
    pool: &Pool,
    id: Uuid,
    choices: &[Choice],
    wait: i32,
    ended: bool,
) -> sqlx::Result<()> {
    let available = match pool.engine() {
        Engine::Postgres => Expr::current_timestamp().add(Expr::cust_with_expr(
            "make_interval(secs => $1)",
            Func::cast_as(Expr::val(wait), "int"),
        )),
        Engine::Sqlite => Expr::val(Utc::now() + TimeDelta::seconds(i64::from(wait))),
    };
    let stmt = update_capture(id)
        .value("available_at", available)
        .value("attempts", Expr::col("attempts").add(i32::from(ended)))
        .value("choices", json(choices)?)
        .take();
    query_pool!(pool, stmt, query_with, execute)?;
    Ok(())
}

async fn fail(pool: &Pool, id: Uuid, error: &str) -> sqlx::Result<bool> {
    let stmt = update_capture(id)
        .value("state", "failed")
        .value("error", error)
        .value("choices", empty_choices())
        .take();
    query_pool!(pool, stmt, query_with, execute)?;
    Ok(true)
}
