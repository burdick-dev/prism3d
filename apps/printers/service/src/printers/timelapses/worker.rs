//! One encoder for the single printer service (ADR 0010). Machines owns
//! the queue: processing/running rows resume after a process restart. No
//! database transaction or printer-session lock spans an encode.
mod publish;
mod store;

#[cfg(test)]
mod tests;

use std::time::Duration;

use tokio::sync::{mpsc, watch};
use uuid::Uuid;

use super::super::Sessions;
use super::encode::{self, Edit, Movie, Source};
use super::native;
use crate::database::Pool;
use store::Capture;

/// Run once alongside the HTTP service, after migrations and session startup.
pub async fn run_timelapses(pool: Pool, sessions: Sessions) {
    tokio::join!(work(&pool, &sessions, true), work(&pool, &sessions, false));
}

async fn work(pool: &Pool, sessions: &Sessions, scan: bool) {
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

async fn next(pool: &Pool, sessions: &Sessions) -> sqlx::Result<bool> {
    // A closed or replaced job cannot accumulate more frames, even if
    // the last session was interrupted during printer removal.
    store::queue_closed_captures(pool).await?;
    let Some(pending) = store::next(pool).await? else {
        return Ok(false);
    };
    match pending.render {
        Some(id) => edit(pool, pending.id, id).await?,
        None => original(pool, sessions, pending.id).await?,
    }
    Ok(true)
}

async fn original(pool: &Pool, sessions: &Sessions, id: Uuid) -> sqlx::Result<()> {
    let clip = store::capture(pool, id).await?;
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
    pool: &Pool,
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

async fn feed(pool: &Pool, id: Uuid, tx: mpsc::Sender<Vec<u8>>) -> sqlx::Result<i32> {
    use futures::TryStreamExt;
    let mut frames = store::frames(pool, id);
    let mut sent = 0;
    while let Some(bytes) = frames.try_next().await? {
        if tx.send(bytes).await.is_err() {
            break;
        }
        sent += 1;
    }
    Ok(sent)
}

async fn edit(pool: &Pool, clip: Uuid, id: Uuid) -> sqlx::Result<()> {
    let Some((row, video)) = store::begin_render(pool, clip, id).await? else {
        return Ok(());
    };
    let spec = Edit {
        start: row.start_seconds,
        end: row.end_seconds,
        speed: row.speed,
        volume: row.volume,
        music: row.music,
    };
    let (progress, latest) = watch::channel(0);
    let encoding = async move {
        let video = video.ok_or(encode::INVALID)?;
        let bytes = 0..video.size;
        let reader = video
            .open(pool.clone(), bytes)
            .map_err(encode::read_failed)?;
        encode::encode(Source::Saved(reader), Some(spec), progress).await
    };
    tokio::pin!(encoding);
    let mut check = tokio::time::interval(Duration::from_millis(500));
    loop {
        tokio::select! {
            result = &mut encoding => {
                return publish::edit(pool, clip, id, row.replace_original, result).await;
            }
            _ = check.tick() => {
                let percent = i32::from(*latest.borrow()).min(99);
                if !store::progress(pool, id, percent).await? {
                    // Cancellation removes the row. Dropping the future terminates FFmpeg.
                    return Ok(());
                }
            }
        }
    }
}
