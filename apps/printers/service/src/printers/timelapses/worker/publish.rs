use prism3d_contracts::storage::objects_v1::StorageError;
use sea_query::{BinOper, CaseStatement, Expr, ExprTrait, LockType, Query};
use uuid::Uuid;

use super::super::managed::{
    ClipStorage, ClipStorageError, Publication, Purpose, Selection, lock_render,
};
use super::Movie;
use crate::database::{Pool, Transaction, expressions, query_pool, query_tx};

#[cfg(test)]
mod tests;

pub(super) struct EditTarget {
    pub clip: Uuid,
    pub id: Uuid,
    pub revision: Uuid,
    pub replace: bool,
}

enum Payload {
    Inline(Vec<u8>),
    Managed(Publication),
}

impl Payload {
    async fn prepare(
        pool: &Pool,
        storage: Option<&ClipStorage>,
        selection: Selection,
        result: Result<Movie, &'static str>,
    ) -> Result<(Self, f64), &'static str> {
        let Movie { bytes, duration } = result?;
        let Some(storage) = storage else {
            return Ok((Self::Inline(bytes), duration));
        };
        match storage.put(pool, selection, bytes).await {
            Ok((published, _)) => Ok((Self::Managed(published), duration)),
            Err(error) => {
                tracing::warn!(%error, "timelapse publication could not be confirmed");
                if matches!(error, ClipStorageError::Storage(StorageError::Capacity)) {
                    return Err("Not enough storage space for the timelapse.");
                }
                Err("Could not store the timelapse.")
            }
        }
    }

    async fn link(self, tx: &mut Transaction<'_>) -> sqlx::Result<(Option<Vec<u8>>, Option<Uuid>)> {
        match self {
            Self::Inline(bytes) => Ok((Some(bytes), None)),
            Self::Managed(publication) => Ok((None, Some(publication.link(tx).await?))),
        }
    }
}

pub(in crate::printers::timelapses) async fn original(
    pool: &Pool,
    storage: Option<&ClipStorage>,
    id: Uuid,
    revision: Uuid,
    result: Result<Movie, &'static str>,
) -> sqlx::Result<()> {
    let selection = Selection {
        clip: id,
        revision,
        purpose: Purpose::Capture,
    };
    let result = Payload::prepare(pool, storage, selection, result).await;
    let mut tx = pool.begin().await?;
    match result {
        Ok((payload, duration)) => {
            let (video, object) = payload.link(&mut tx).await?;
            let update = Query::update()
                .table("timelapses")
                .value("state", "ready")
                .value("video", video)
                .value("media_id", object)
                .value("duration", duration)
                .value("frame_bytes", 0_i64)
                .value("baseline", None::<serde_json::Value>)
                .value("selected_file", None::<serde_json::Value>)
                .value("error", None::<String>)
                .and_where(Expr::col("id").eq(id))
                .and_where(Expr::col("revision").eq(revision))
                .and_where(Expr::col("state").eq("processing"))
                .take();
            if query_tx!(&mut tx, update, query_with, execute)?.rows_affected() != 1 {
                return tx.rollback().await;
            }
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
                .and_where(Expr::col("revision").eq(revision))
                .and_where(Expr::col("state").eq("processing"))
                .take();
            query_tx!(&mut tx, update, query_with, execute)?;
        }
    }
    tx.commit().await
}

pub(super) async fn fail_edit(
    pool: &Pool,
    clip: Uuid,
    id: Uuid,
    message: &'static str,
) -> sqlx::Result<()> {
    let stmt = Query::update()
        .table("timelapse_renders")
        .value("state", "failed")
        .value("error", message)
        .value("music", None::<Vec<u8>>)
        .and_where(Expr::col("id").eq(id))
        .and_where(Expr::col("clip_id").eq(clip))
        .and_where(Expr::col("state").eq("running"))
        .take();
    query_pool!(pool, stmt, query_with, execute)?;
    Ok(())
}

pub(super) async fn edit(
    pool: &Pool,
    storage: Option<&ClipStorage>,
    target: EditTarget,
    result: Result<Movie, &'static str>,
) -> sqlx::Result<()> {
    let EditTarget {
        clip,
        id,
        revision,
        replace,
    } = target;
    let purpose = if replace {
        Purpose::Replace(id)
    } else {
        Purpose::Copy(id)
    };
    let selection = Selection {
        clip,
        revision,
        purpose,
    };
    let (payload, duration) = match Payload::prepare(pool, storage, selection, result).await {
        Ok(prepared) => prepared,
        Err(message) => return fail_edit(pool, clip, id, message).await,
    };
    let mut tx = pool.begin().await?;
    let lock = Query::select()
        .column("revision")
        .from("timelapses")
        .and_where(Expr::col("id").eq(clip))
        .and_where(Expr::col("state").eq("ready"))
        .lock(LockType::Update)
        .take();
    let current: Option<Uuid> = query_tx!(&mut tx, lock, query_scalar_with, fetch_optional)?;
    if current != Some(revision) {
        tx.rollback().await?;
        return fail_edit(pool, clip, id, "The source timelapse changed.").await;
    }
    if !lock_render(&mut tx, clip, id).await? {
        // Cancellation won the race with the encoder, or a new edit replaced it.
        return tx.rollback().await;
    }
    // Link before consuming the render so the retirement trigger only sees
    // abandoned outputs. The exact running render is locked until commit.
    if replace {
        replace_clip(&mut tx, clip, payload, duration).await?;
    } else {
        copy_clip(&mut tx, clip, payload, duration).await?;
    }
    let delete = Query::delete()
        .from_table("timelapse_renders")
        .and_where(Expr::col("id").eq(id))
        .take();
    query_tx!(&mut tx, delete, query_with, execute)?;
    tx.commit().await
}

async fn replace_clip(
    tx: &mut Transaction<'_>,
    clip: Uuid,
    payload: Payload,
    duration: f64,
) -> sqlx::Result<()> {
    let (video, object) = payload.link(tx).await?;
    let stmt = Query::update()
        .table("timelapses")
        .value("video", video)
        .value("media_id", object)
        .value("duration", duration)
        .value("kind", "edited")
        .value("revision", expressions::uuid(tx.engine()))
        .and_where(Expr::col("id").eq(clip))
        .take();
    if query_tx!(tx, stmt, query_with, execute)?.rows_affected() != 1 {
        return Err(sqlx::Error::RowNotFound);
    }
    Ok(())
}

async fn copy_clip(
    tx: &mut Transaction<'_>,
    clip: Uuid,
    payload: Payload,
    duration: f64,
) -> sqlx::Result<()> {
    let (video, object) = payload.link(tx).await?;
    let source = Query::select()
        .columns(["job_id", "printer_id", "printer_name"])
        .expr(Expr::col("name").binary(BinOper::Custom("||"), " · Edit"))
        .expr("edited")
        .expr("ready")
        .column("layers")
        .expr(video)
        .expr(object)
        .expr(duration)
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
            "media_id",
            "duration",
            "incomplete",
            "created_at",
            "available_at",
        ])
        .select_from(source)
        .expect("the edit query selects each timelapse column")
        .take();
    if query_tx!(tx, stmt, query_with, execute)?.rows_affected() != 1 {
        return Err(sqlx::Error::RowNotFound);
    }
    Ok(())
}
