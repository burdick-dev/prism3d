//! One encoder for the single printer service (ADR 0010). Postgres owns
//! the queue: processing/running rows resume after a process restart. No
//! database transaction or printer-session lock spans an encode.
mod publish;

use std::time::Duration;

use sqlx::{PgPool, types::Json};
use tokio::sync::{mpsc, watch};
use uuid::Uuid;

use super::super::{Sessions, bambu::timelapse::Recording};
use super::encode::{self, Edit, Movie, Source};
use super::native;

/// Run once alongside the HTTP service, after migrations and session startup.
pub async fn run_timelapses(pool: PgPool, sessions: Sessions) {
    tokio::join!(work(&pool, &sessions, true), work(&pool, &sessions, false));
}

async fn work(pool: &PgPool, sessions: &Sessions, scan: bool) {
    while !pool.is_closed() {
        let result = if scan {
            native::scan(pool, sessions).await
        } else {
            next(pool, sessions).await
        };
        match result {
            Ok(true) => continue,
            Ok(false) => {}
            Err(error) => tracing::warn!(%error, "timelapse work deferred"),
        }
        tokio::select! {
            () = pool.close_event() => break,
            () = tokio::time::sleep(Duration::from_secs(2)) => {}
        }
    }
}

#[derive(sqlx::FromRow)]
struct Pending {
    id: Uuid,
    render: Option<Uuid>,
}

async fn next(pool: &PgPool, sessions: &Sessions) -> sqlx::Result<bool> {
    // A closed or replaced job cannot accumulate more frames, even if
    // the last session was interrupted during printer removal.
    sqlx::query(
        "update timelapses t set state='processing' from jobs j
         where j.id=t.job_id and t.kind='layers' and t.state='capturing'
         and j.ended_at is not null",
    )
    .execute(pool)
    .await?;
    let Some(pending) = sqlx::query_as::<_, Pending>(
        "select id,render from (
          select id,null::uuid as render,available_at as queued from timelapses where state='processing'
          union all
          select clip_id,id,created_at from timelapse_renders where state in ('queued','running')
         ) candidates order by queued limit 1"
    ).fetch_optional(pool).await? else { return Ok(false) };
    match pending.render {
        Some(id) => edit(pool, pending.id, id).await?,
        None => original(pool, sessions, pending.id).await?,
    }
    Ok(true)
}

#[derive(sqlx::FromRow)]
struct Capture {
    kind: String,
    printer_id: Uuid,
    rotation: i16,
    layers: Option<i32>,
    selected_file: Option<Json<Recording>>,
}

async fn original(pool: &PgPool, sessions: &Sessions, id: Uuid) -> sqlx::Result<()> {
    let clip = sqlx::query_as::<_, Capture>(
        "select kind, printer_id, rotation, layers, selected_file from timelapses where id=$1",
    )
    .bind(id)
    .fetch_one(pool)
    .await?;
    let (progress, _) = watch::channel(0);
    let result = if clip.kind == "bambu" {
        import(pool, sessions, id, &clip, progress).await
    } else if let Some(count) = clip.layers.filter(|n| *n > 0) {
        let (tx, frames) = mpsc::channel(2);
        let source = Source::Layers {
            frames,
            rotation: clip.rotation,
        };
        let (sent, movie) =
            tokio::join!(feed(pool, id, tx), encode::encode(source, None, progress));
        match movie {
            Ok(_) if sent? != count => Err("Not all layer frames could be read."),
            other => other,
        }
    } else {
        Err("No frames recorded. Check layer reporting and the shared snapshot source.")
    };
    publish::original(pool, id, result).await
}

async fn import(
    pool: &PgPool,
    sessions: &Sessions,
    id: Uuid,
    clip: &Capture,
    progress: watch::Sender<u8>,
) -> Result<Movie, &'static str> {
    let file = clip
        .selected_file
        .as_ref()
        .ok_or("No recording selected.")?;
    let bytes = native::download(pool, sessions, id, clip.printer_id, file).await?;
    encode::encode(Source::Native(bytes), None, progress).await
}

async fn feed(pool: &PgPool, id: Uuid, tx: mpsc::Sender<Vec<u8>>) -> sqlx::Result<i32> {
    use futures::TryStreamExt;
    let mut frames =
        sqlx::query_scalar("select jpeg from timelapse_frames where clip_id=$1 order by layer")
            .bind(id)
            .fetch(pool);
    let mut sent = 0;
    while let Some(bytes) = frames.try_next().await? {
        if tx.send(bytes).await.is_err() {
            break;
        }
        sent += 1;
    }
    Ok(sent)
}

#[derive(sqlx::FromRow)]
struct Render {
    start_seconds: f64,
    end_seconds: f64,
    speed: f64,
    volume: i32,
    music: Option<Vec<u8>>,
    video: Vec<u8>,
    replace_original: bool,
}

async fn edit(pool: &PgPool, clip: Uuid, id: Uuid) -> sqlx::Result<()> {
    let Some(row) = sqlx::query_as::<_,Render>(
        "update timelapse_renders r set state='running',progress=0 from timelapses t
         where r.id=$1 and t.id=r.clip_id and r.state in ('queued','running')
         returning r.start_seconds,r.end_seconds,r.speed,r.volume,r.music,t.video,r.replace_original"
    ).bind(id).fetch_optional(pool).await? else { return Ok(()) };
    let spec = Edit {
        start: row.start_seconds,
        end: row.end_seconds,
        speed: row.speed,
        // A stored volume a byte cannot hold is over 100, which the encoder refuses.
        volume: u8::try_from(row.volume).unwrap_or(u8::MAX),
        music: row.music,
    };
    let (progress, latest) = watch::channel(0);
    let encoding = encode::encode(Source::Saved(row.video), Some(spec), progress);
    tokio::pin!(encoding);
    let mut check = tokio::time::interval(Duration::from_millis(500));
    loop {
        tokio::select! {
            result = &mut encoding => {
                return publish::edit(pool, clip, id, row.replace_original, result).await;
            }
            _ = check.tick() => {
                let percent = i32::from(*latest.borrow()).min(99);
                let result = sqlx::query("update timelapse_renders set progress=$2 where id=$1 and state='running'")
                    .bind(id).bind(percent).execute(pool).await?;
                if result.rows_affected() == 0 {
                    // Cancellation removes the row. Dropping the future terminates FFmpeg.
                    return Ok(());
                }
            }
        }
    }
}
