//! Keep the library projection separate from the worker's private inputs and video.
use sqlx::{PgConnection, PgPool, PgTransaction};
use uuid::Uuid;

use super::Library;
use crate::printers::Protocol;

pub(super) async fn library(pool: &PgPool) -> sqlx::Result<Library> {
    let printers = sqlx::query_as(
        "select id, name, protocol = $1 as bambu, timelapse_mode as mode
         from printers where address is not null order by name, id",
    )
    .bind(Protocol::Bambu.as_str())
    .fetch_all(pool)
    .await?;
    let clips = sqlx::query_as(
        "select t.id, t.revision, t.incomplete, t.printer_id, t.printer_name, t.name, t.kind,
                extract(epoch from t.created_at)::float8 as created_at,
                t.layers, t.duration, t.state, t.error,
                array(select jsonb_build_object('id', choice->>'id', 'name', choice->>'name')
                      from jsonb_array_elements(t.choices) choice where t.state='review') as choices,
                case when r.id is not null then jsonb_build_object(
                    'id', r.id, 'progress', r.progress, 'state', r.state, 'error', r.error
                ) end as render
         from timelapses t left join timelapse_renders r on r.clip_id = t.id
         order by t.created_at desc, t.id desc",
    )
    .fetch_all(pool)
    .await?;
    Ok(Library { printers, clips })
}

pub(super) async fn lock_printers(
    db: &mut PgConnection,
    ids: &[Uuid],
) -> sqlx::Result<Vec<(Uuid, bool, String)>> {
    sqlx::query_as(
        "select id, protocol = $2, timelapse_mode from printers
         where id = any($1) and address is not null order by id for update",
    )
    .bind(ids)
    .bind(Protocol::Bambu.as_str())
    .fetch_all(db)
    .await
}

pub(super) async fn save(
    db: &mut PgConnection,
    ids: &[Uuid],
    modes: &[String],
) -> sqlx::Result<()> {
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

pub(super) async fn remove(mut tx: PgTransaction<'_>, id: Uuid) -> sqlx::Result<Removal> {
    let busy: Option<bool> = sqlx::query_scalar(
        "select state in ('capturing', 'processing') from timelapses where id = $1 for update",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(busy) = busy else {
        return Ok(Removal::Missing);
    };
    // A render may have been queued while waiting for the clip lock.
    // Check in a new statement, locking even a failed render against retries.
    let rendering: Option<bool> = sqlx::query_scalar(
        "select state in ('queued', 'running') from timelapse_renders
         where clip_id = $1 for update",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?;
    if busy || rendering == Some(true) {
        return Ok(Removal::Busy);
    }
    sqlx::query("delete from timelapses where id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(Removal::Deleted)
}
