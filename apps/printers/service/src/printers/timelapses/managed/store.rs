use prism3d_contracts::storage::objects_v1::{Content, LocationId, VERSION, WriteRequest};
use sea_query::{Expr, ExprTrait, LockType, OnConflict, Order, Query};
use uuid::Uuid;

use super::{Publication, Purpose, Selection};
use crate::database::{Pool, Transaction, query_pool, query_tx};

const HISTORY: &str = "timelapse_storage";
const MEDIA: &str = "timelapse_media";

pub(super) mod retirement;
mod snapshot;

pub(super) async fn bind(pool: &Pool, lineage: Option<Uuid>) -> sqlx::Result<()> {
    let version = i32::from(VERSION);
    let mut tx = pool.begin().await?;
    if let Some(id) = lineage {
        let insert = Query::insert()
            .into_table(HISTORY)
            .columns(["singleton", "lineage", "contract_version"])
            .values_panic([1_i32.into(), id.into(), version.into()])
            .on_conflict(OnConflict::column("singleton").do_nothing().to_owned())
            .take();
        query_tx!(&mut tx, insert, query_with, execute)?;
    }
    let query = Query::select()
        .columns(["lineage", "contract_version"])
        .from(HISTORY)
        .take();
    let saved: Option<(Uuid, i32)> = query_tx!(&mut tx, query, query_as_with, fetch_optional)?;
    if saved != lineage.map(|id| (id, version)) {
        return Err(sqlx::Error::Protocol(
            "timelapse Storage history mismatch".into(),
        ));
    }
    tx.commit().await
}

fn matches(selection: Selection, content: Content) -> sqlx::Result<Expr> {
    let (purpose, operation) = selection.operation();
    let size = i32::try_from(content.bytes).map_err(|e| sqlx::Error::Encode(e.into()))?;
    Ok(Expr::col("source_clip")
        .eq(selection.clip)
        .and(Expr::col("source_revision").eq(selection.revision))
        .and(Expr::col("purpose").eq(purpose))
        .and(Expr::col("operation_id").eq(operation))
        .and(Expr::col("bytes").eq(size))
        .and(Expr::col("sha256").eq(content.sha256.to_vec()))
        .and(Expr::col("retirement").eq(0_i16))
        .and(Expr::col("object_id").is_null()))
}

// Order creation of an intent against the owner's retirement triggers. An
// already-canceled operation must not create a fresh, untracked reservation.
async fn lock_source(tx: &mut Transaction<'_>, selection: Selection) -> sqlx::Result<()> {
    let expected = match selection.purpose {
        Purpose::Capture => "processing",
        Purpose::Replace(_) | Purpose::Copy(_) | Purpose::Migrate => "ready",
    };
    let source = Query::select()
        .column("id")
        .from("timelapses")
        .and_where(Expr::col("id").eq(selection.clip))
        .and_where(Expr::col("revision").eq(selection.revision))
        .and_where(Expr::col("state").eq(expected))
        .lock(LockType::Update)
        .take();
    let _: Uuid = query_tx!(&mut *tx, source, query_scalar_with, fetch_one)?;
    if let Purpose::Replace(render) | Purpose::Copy(render) = selection.purpose
        && !lock_render(tx, selection.clip, render).await?
    {
        return Err(sqlx::Error::RowNotFound);
    }
    Ok(())
}

// Both the initial claim and final publication lock the render before its
// output, in the same order as the cancellation trigger.
pub(in crate::printers::timelapses) async fn lock_render(
    tx: &mut Transaction<'_>,
    clip: Uuid,
    id: Uuid,
) -> sqlx::Result<bool> {
    let edit = Query::select()
        .column("id")
        .from("timelapse_renders")
        .and_where(Expr::col("id").eq(id))
        .and_where(Expr::col("clip_id").eq(clip))
        .and_where(Expr::col("state").eq("running"))
        .lock(LockType::Update)
        .take();
    let active: Option<Uuid> = query_tx!(tx, edit, query_scalar_with, fetch_optional)?;
    Ok(active.is_some())
}

/// Never reuse a write based on a digest. An exact operation keeps its
/// original destination even if the default changes during a restart.
pub(super) async fn claim(
    pool: &Pool,
    selection: Selection,
    location: LocationId,
    content: Content,
) -> sqlx::Result<WriteRequest> {
    let (purpose, operation) = selection.operation();
    let size = i32::try_from(content.bytes).map_err(|e| sqlx::Error::Encode(e.into()))?;
    let insert = Query::insert()
        .into_table(MEDIA)
        .columns([
            "write_id",
            "source_clip",
            "source_revision",
            "operation_id",
            "purpose",
            "location_id",
            "bytes",
            "sha256",
        ])
        .values_panic([
            Uuid::new_v4().into(),
            selection.clip.into(),
            selection.revision.into(),
            operation.into(),
            purpose.into(),
            Uuid::from(location).into(),
            size.into(),
            content.sha256.to_vec().into(),
        ])
        .on_conflict(
            OnConflict::columns(["source_clip", "purpose", "operation_id"])
                .do_nothing()
                .to_owned(),
        )
        .take();
    let mut tx = pool.begin().await?;
    lock_source(&mut tx, selection).await?;
    query_tx!(&mut tx, insert, query_with, execute)?;
    let query = Query::select()
        .columns(["write_id", "location_id"])
        .from(MEDIA)
        .and_where(matches(selection, content)?)
        .take();
    let (id, destination): (Uuid, Uuid) = query_tx!(&mut tx, query, query_as_with, fetch_one)?;
    tx.commit().await?;
    Ok(WriteRequest {
        id: id.into(),
        location: destination.into(),
        content,
    })
}

pub(super) async fn link(tx: &mut Transaction<'_>, publication: Publication) -> sqlx::Result<Uuid> {
    let id = Uuid::from(publication.reference.object);
    let request = publication.request;
    let mut update = Query::update();
    update
        .table(MEDIA)
        .value("object_id", id)
        .and_where(Expr::col("write_id").eq(Uuid::from(request.id)))
        .and_where(Expr::col("location_id").eq(Uuid::from(request.location)))
        .and_where(matches(publication.selection, request.content)?);
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    if let Some(assignment) = publication.assignment {
        super::tiering::journal(&mut update, *assignment)?;
    }
    if query_tx!(tx, update, query_with, execute)?.rows_affected() != 1 {
        return Err(sqlx::Error::RowNotFound);
    }
    Ok(id)
}

fn eligible() -> Expr {
    let rendering = Query::select()
        .column("clip_id")
        .from("timelapse_renders")
        .and_where(Expr::col("clip_id").equals(("timelapses", "id")))
        .and_where(Expr::col("state").is_in(["queued", "running"]))
        .take();
    Expr::col("state")
        .eq("ready")
        .and(Expr::col("video").is_not_null())
        .and(Expr::col("media_id").is_null())
        .and(Expr::exists(rendering).not())
}

pub(super) async fn next_inline(pool: &Pool) -> sqlx::Result<Option<(Uuid, Uuid, Vec<u8>)>> {
    let query = Query::select()
        .columns(["id", "revision", "video"])
        .from("timelapses")
        .and_where(eligible())
        .order_by("id", Order::Asc)
        .limit(1)
        .take();
    query_pool!(pool, query, query_as_with, fetch_optional)
}

pub(super) async fn switch_inline(
    pool: &Pool,
    publication: Publication,
    original: Vec<u8>,
) -> sqlx::Result<()> {
    let selection = publication.selection;
    let mut tx = pool.begin().await?;
    let object = publication.link(&mut tx).await?;
    let update = Query::update()
        .table("timelapses")
        .value("media_id", object)
        .value("video", None::<Vec<u8>>)
        .and_where(Expr::col("id").eq(selection.clip))
        .and_where(Expr::col("revision").eq(selection.revision))
        .and_where(Expr::col("video").eq(original))
        .and_where(eligible())
        .take();
    if query_tx!(&mut tx, update, query_with, execute)?.rows_affected() != 1 {
        return Err(sqlx::Error::RowNotFound);
    }
    tx.commit().await
}
