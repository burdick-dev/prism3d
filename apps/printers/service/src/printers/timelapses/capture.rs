//! Only one snapshot may be in flight per printer. Skip missed layers rather
//! than taking a burst of identical photos after a slow poll or a reconnect.
use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};
use sqlx::PgPool;
use tokio::task::JoinHandle;
use uuid::Uuid;

use super::super::{Cameras, camera, store::Connection};
use crate::database::{Pool, query_pool, query_tx};

const MAX_FRAME_BYTES: i64 = 536_870_912;

#[cfg(test)]
mod tests;

#[derive(Default)]
pub(in crate::printers) struct Recorder {
    previous: Option<(Uuid, i32)>,
    pending: Option<JoinHandle<()>>,
}

impl Drop for Recorder {
    fn drop(&mut self) {
        if let Some(task) = &self.pending {
            task.abort();
        }
    }
}

impl Recorder {
    pub(in crate::printers) fn observe(
        &mut self,
        pool: &Pool,
        cameras: &Cameras,
        printer: &Connection,
        job: Uuid,
        layer: Option<u32>,
    ) {
        let Some(layer) = layer.and_then(|n| i32::try_from(n).ok()).filter(|n| *n > 0) else {
            return;
        };
        if self
            .previous
            .is_some_and(|(last, number)| last == job && layer <= number)
            || self
                .pending
                .as_ref()
                .is_some_and(|task| !task.is_finished())
        {
            return;
        }
        self.previous = Some((job, layer));
        let (pool, cameras, id, revision) =
            (pool.clone(), cameras.clone(), printer.id, printer.revision);
        self.pending = Some(tokio::spawn(async move {
            if let Err(error) = capture(&pool, &cameras, id, revision, job, layer).await {
                tracing::warn!(%job, layer, %error, "timelapse frame not saved");
            }
        }));
    }
}

async fn capture(
    pool: &Pool,
    cameras: &Cameras,
    printer: Uuid,
    binding: Uuid,
    job: Uuid,
    layer: i32,
) -> sqlx::Result<()> {
    let eligible = eligible_layer(pool, job, binding, layer).await?;
    let Some((revision, allowed)) = eligible else {
        return Ok(());
    };
    if !allowed {
        return incomplete(pool, job).await;
    }
    let Some(jpeg) = camera::fresh_frame(pool, cameras, printer, revision, None).await else {
        return incomplete(pool, job).await;
    };
    if jpeg.len() > 8 * 1024 * 1024 {
        return incomplete(pool, job).await;
    }
    if !save_frame(pool, job, layer, &jpeg).await? {
        incomplete(pool, job).await?;
    }
    Ok(())
}

async fn eligible_layer(
    pool: &Pool,
    job: Uuid,
    binding: Uuid,
    layer: i32,
) -> sqlx::Result<Option<(Uuid, bool)>> {
    let allowed = Expr::col(("t", "still_revision"))
        .equals(("p", "still_revision"))
        .and(Func::coalesce([Expr::col(("t", "layers")), Expr::val(0)]).lt(10_000))
        .and(Expr::col(("t", "frame_bytes")).lt(MAX_FRAME_BYTES));
    let stmt = Query::select()
        .column(("t", "still_revision"))
        .expr(allowed)
        .from_as("timelapses", "t")
        .join_as(
            JoinType::InnerJoin,
            "jobs",
            "j",
            Expr::col(("j", "id")).equals(("t", "job_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            "printers",
            "p",
            Expr::col(("p", "id")).equals(("j", "printer_id")),
        )
        .and_where(Expr::col(("t", "id")).eq(job))
        .and_where(Expr::col(("t", "state")).eq("capturing"))
        .and_where(Expr::col(("t", "kind")).eq("layers"))
        .and_where(Expr::col(("j", "ended_at")).is_null())
        .and_where(Expr::col(("j", "observed_binding")).eq(binding))
        .and_where(Expr::col(("p", "connection_revision")).eq(binding))
        .and_where(Expr::exists(newer_frame("t", layer)).not())
        .take();
    query_pool!(pool, stmt, query_as_with, fetch_optional)
}

fn newer_frame(clip: &'static str, layer: i32) -> SelectStatement {
    Query::select()
        .expr(1)
        .from("timelapse_frames")
        .and_where(Expr::col("clip_id").equals((clip, "id")))
        .and_where(Expr::col("layer").gte(layer))
        .take()
}

async fn save_frame(pool: &Pool, job: Uuid, layer: i32, jpeg: &[u8]) -> sqlx::Result<bool> {
    match pool {
        Pool::Postgres(pool) => save_frame_postgres(pool, job, layer, jpeg).await,
        Pool::Sqlite(_) => save_frame_sqlite(pool, job, layer, jpeg).await,
    }
}

async fn save_frame_postgres(
    pool: &PgPool,
    job: Uuid,
    layer: i32,
    jpeg: &[u8],
) -> sqlx::Result<bool> {
    // The PostgreSQL data-modifying CTE inserts the frame only from the row that
    // actually accepted its byte and layer counts. It binds the large JPEG once.
    // ast-grep-ignore: owner-handwritten-query
    let saved = sqlx::query(
        "with accepted as (
           update timelapses t set frame_bytes=frame_bytes+octet_length($3::bytea),
               layers=coalesce(layers,0)+1
           from jobs j join printers p on p.id=j.printer_id
           where t.id=$1 and t.job_id=j.id and t.state='capturing' and j.ended_at is null
             and p.connection_revision=j.observed_binding and p.still_revision=t.still_revision
             and frame_bytes+octet_length($3::bytea)<=$4
             and not exists(select from timelapse_frames where clip_id=t.id and layer>=$2)
           returning t.id
         ) insert into timelapse_frames(clip_id,layer,jpeg) select id,$2,$3 from accepted",
    )
    .bind(job)
    .bind(layer)
    .bind(jpeg)
    .bind(MAX_FRAME_BYTES)
    .execute(pool)
    .await?;
    Ok(saved.rows_affected() != 0)
}

async fn save_frame_sqlite(pool: &Pool, job: Uuid, layer: i32, jpeg: &[u8]) -> sqlx::Result<bool> {
    // Reserve the writer before rechecking the binding, camera and job. A
    // failed frame insert must roll back the accepted budget and layer count.
    let mut tx = pool.begin().await?;
    let current = Query::select()
        .expr(1)
        .from_as("jobs", "j")
        .join_as(
            JoinType::InnerJoin,
            "printers",
            "p",
            Expr::col(("p", "id")).equals(("j", "printer_id")),
        )
        .and_where(Expr::col(("j", "id")).equals(("timelapses", "job_id")))
        .and_where(Expr::col(("j", "ended_at")).is_null())
        .and_where(Expr::col(("p", "connection_revision")).equals(("j", "observed_binding")))
        .and_where(Expr::col(("p", "still_revision")).equals(("timelapses", "still_revision")))
        .take();
    let jpeg_bytes =
        i64::try_from(jpeg.len()).map_err(|error| sqlx::Error::Encode(Box::new(error)))?;
    let total = Expr::col("frame_bytes").add(jpeg_bytes);
    let update = Query::update()
        .table("timelapses")
        .value("frame_bytes", total.clone())
        .value(
            "layers",
            Func::coalesce([Expr::col("layers"), Expr::val(0)]).add(1),
        )
        .and_where(Expr::col("id").eq(job))
        .and_where(Expr::col("state").eq("capturing"))
        .and_where(total.lte(MAX_FRAME_BYTES))
        .and_where(Expr::exists(current))
        .and_where(Expr::exists(newer_frame("timelapses", layer)).not())
        .take();
    if query_tx!(&mut tx, update, query_with, execute)?.rows_affected() == 0 {
        tx.rollback().await?;
        return Ok(false);
    }
    let insert = Query::insert()
        .into_table("timelapse_frames")
        .columns(["clip_id", "layer", "jpeg"])
        .values([Expr::val(job), Expr::val(layer), Expr::val(jpeg.to_vec())])
        .expect("the accepted frame supplies one value per column")
        .take();
    query_tx!(&mut tx, insert, query_with, execute)?;
    tx.commit().await?;
    Ok(true)
}

async fn incomplete(pool: &Pool, job: Uuid) -> sqlx::Result<()> {
    let stmt = Query::update()
        .table("timelapses")
        .value("incomplete", true)
        .and_where(Expr::col("id").eq(job))
        .and_where(Expr::col("incomplete").not())
        .take();
    query_pool!(pool, stmt, query_with, execute)?;
    Ok(())
}
