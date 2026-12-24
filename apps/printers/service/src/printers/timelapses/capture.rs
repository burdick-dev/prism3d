//! Only one snapshot may be in flight per printer. Skip missed layers rather
//! than taking a burst of identical photos after a slow poll or a reconnect.
use sea_query::{Expr, ExprTrait, Func, JoinType, PostgresQueryBuilder, Query, SelectStatement};
use sea_query_sqlx::SqlxBinder;
use sqlx::{AssertSqlSafe, PgPool};
use tokio::task::JoinHandle;
use uuid::Uuid;

use super::super::{Cameras, camera, store::Connection};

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
        pool: &PgPool,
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
    pool: &PgPool,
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
    pool: &PgPool,
    job: Uuid,
    binding: Uuid,
    layer: i32,
) -> sqlx::Result<Option<(Uuid, bool)>> {
    let allowed = Expr::col(("t", "still_revision"))
        .equals(("p", "still_revision"))
        .and(Func::coalesce([Expr::col(("t", "layers")), Expr::val(0)]).lt(10_000))
        .and(Expr::col(("t", "frame_bytes")).lt(536_870_912_i64));
    let (sql, args) = Query::select()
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
        .and_where(Expr::exists(newer_frame(layer)).not())
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_optional(pool)
        .await
}

fn newer_frame(layer: i32) -> SelectStatement {
    Query::select()
        .expr(1)
        .from("timelapse_frames")
        .and_where(Expr::col("clip_id").equals(("t", "id")))
        .and_where(Expr::col("layer").gte(layer))
        .take()
}

async fn save_frame(pool: &PgPool, job: Uuid, layer: i32, jpeg: &[u8]) -> sqlx::Result<bool> {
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
             and frame_bytes+octet_length($3::bytea)<=536870912
             and not exists(select from timelapse_frames where clip_id=t.id and layer>=$2)
           returning t.id
         ) insert into timelapse_frames(clip_id,layer,jpeg) select id,$2,$3 from accepted",
    )
    .bind(job)
    .bind(layer)
    .bind(jpeg)
    .execute(pool)
    .await?;
    Ok(saved.rows_affected() != 0)
}

async fn incomplete(pool: &PgPool, job: Uuid) -> sqlx::Result<()> {
    let (sql, args) = Query::update()
        .table("timelapses")
        .value("incomplete", true)
        .and_where(Expr::col("id").eq(job))
        .and_where(Expr::col("incomplete").not())
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(pool)
        .await?;
    Ok(())
}
