//! Index native recordings without issuing a print or camera command. Only
//! new, stable files are candidates. Never attach the newest file by guess.
mod match_files;
mod review;

use sqlx::{PgPool, types::Json};
use uuid::Uuid;

use super::super::{Protocol, Sessions, bambu::timelapse, store};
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
    pool: &PgPool,
    clip: Uuid,
    printer: Uuid,
) -> Result<store::Connection, &'static str> {
    let saved = store::connection(pool, printer)
        .await
        .map_err(unread)?
        .filter(|c| c.protocol == Protocol::Bambu)
        .ok_or(REPLACED)?;
    let valid: bool = sqlx::query_scalar(
        "select exists(select from timelapses t join jobs j on j.id=t.job_id
         where t.id=$1 and j.printer_id=$2 and j.observed_binding=$3 and t.kind='bambu')",
    )
    .bind(clip)
    .bind(printer)
    .bind(saved.revision)
    .fetch_one(pool)
    .await
    .map_err(unread)?;
    if valid { Ok(saved) } else { Err(REPLACED) }
}

/// Logs why the saved connection could not be read. The clip is refused as if it had changed.
fn unread(error: sqlx::Error) -> &'static str {
    tracing::warn!(%error, "the printer connection of a timelapse was not read");
    REPLACED
}

pub(super) async fn download(
    pool: &PgPool,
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
pub(super) async fn scan(pool: &PgPool, sessions: &Sessions) -> sqlx::Result<bool> {
    let Some(row) = sqlx::query_as::<_, Scan>(
        "select t.id, t.printer_id, floor(extract(epoch from j.started_at))::bigint as started,
          ceil(extract(epoch from j.ended_at))::bigint as ended, t.confirmed_end,t.baseline,t.choices,t.attempts,
          (select floor(extract(epoch from min(n.started_at)))::bigint from jobs n
           where n.observed_printer_id=t.printer_id and n.started_at>j.started_at) as next_start
         from timelapses t join jobs j on j.id=t.job_id
         where t.state='capturing' and t.kind='bambu' and t.available_at<=now()
          and (t.baseline is null or j.ended_at is not null)
         order by t.available_at limit 1",
    )
    .fetch_optional(pool)
    .await?
    else {
        return Ok(false);
    };
    let files = match connection(pool, row.id, row.printer_id).await {
        Ok(saved) => timelapse::list(&saved, sessions.bambu_trust(), sessions.files_port()).await,
        Err(reason) => return fail(pool, row.id, reason).await,
    };
    match (row.ended, files) {
        (None, Ok(before)) => {
            sqlx::query(
                "update timelapses set baseline=$2,attempts=0 where id=$1 and state='capturing'
                        and exists(select from jobs where id=$1 and ended_at is null)",
            )
            .bind(row.id)
            .bind(Json(before))
            .execute(pool)
            .await?;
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

async fn apply(pool: &PgPool, row: &Scan, result: Match) -> sqlx::Result<()> {
    match result {
        Match::Wait(choices) if row.attempts < 8 => {
            postpone(pool, row.id, &choices, 5, true).await?;
        }
        Match::Wait(_) => {
            fail(pool, row.id, MISSING).await?;
        }
        Match::Review(choices) => {
            sqlx::query(
                "update timelapses set state='review',choices=$2
                         where id=$1 and state='capturing'",
            )
            .bind(row.id)
            .bind(Json(choices))
            .execute(pool)
            .await?;
        }
        Match::One(file) => {
            sqlx::query(
                "update timelapses set state='processing',choices='[]',selected_file=$2
                         where id=$1 and state='capturing'",
            )
            .bind(row.id)
            .bind(Json(file))
            .execute(pool)
            .await?;
        }
    }
    Ok(())
}

async fn postpone(
    pool: &PgPool,
    id: Uuid,
    choices: &[Choice],
    wait: i32,
    ended: bool,
) -> sqlx::Result<()> {
    sqlx::query(
        "update timelapses set available_at=now()+make_interval(secs=>$2::int),
               attempts=attempts+$4,choices=$3 where id=$1 and state='capturing'",
    )
    .bind(id)
    .bind(wait)
    .bind(Json(choices))
    .bind(i32::from(ended))
    .execute(pool)
    .await?;
    Ok(())
}

async fn fail(pool: &PgPool, id: Uuid, error: &str) -> sqlx::Result<bool> {
    sqlx::query("update timelapses set state='failed',error=$2,choices='[]' where id=$1 and state='capturing'")
        .bind(id).bind(error).execute(pool).await?;
    Ok(true)
}
