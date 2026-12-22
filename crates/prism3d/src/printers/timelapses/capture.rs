//! Only one snapshot may be in flight per printer. Skip missed layers rather
//! than taking a burst of identical photos after a slow poll or a reconnect.
use sqlx::PgPool;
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
    let eligible: Option<(Uuid, bool)> = sqlx::query_as(
        "select t.still_revision, t.still_revision=p.still_revision and coalesce(t.layers,0)<10000
            and t.frame_bytes<536870912 from timelapses t
         join jobs j on j.id=t.job_id join printers p on p.id=j.printer_id
         where t.id=$1 and t.state='capturing' and t.kind='layers'
           and j.ended_at is null and j.observed_binding=$2 and p.connection_revision=$2
           and not exists(select from timelapse_frames where clip_id=t.id and layer>=$3)",
    )
    .bind(job)
    .bind(binding)
    .bind(layer)
    .fetch_optional(pool)
    .await?;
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
    .bind(jpeg.as_ref())
    .execute(pool)
    .await?;
    if saved.rows_affected() == 0 {
        incomplete(pool, job).await?;
    }
    Ok(())
}

async fn incomplete(pool: &PgPool, job: Uuid) -> sqlx::Result<()> {
    sqlx::query("update timelapses set incomplete=true where id=$1 and not incomplete")
        .bind(job)
        .execute(pool)
        .await?;
    Ok(())
}
