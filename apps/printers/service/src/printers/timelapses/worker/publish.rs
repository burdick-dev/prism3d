use sqlx::PgPool;
use uuid::Uuid;

use super::Movie;

#[cfg(test)]
mod tests;

pub(super) async fn original(
    pool: &PgPool,
    id: Uuid,
    result: Result<Movie, &'static str>,
) -> sqlx::Result<()> {
    let mut tx = pool.begin().await?;
    match result {
        Ok(movie) => {
            sqlx::query("update timelapses set state='ready',video=$2,duration=$3,
                        frame_bytes=0,baseline=null,selected_file=null,error=null where id=$1 and state='processing'")
                .bind(id).bind(movie.bytes).bind(movie.duration).execute(&mut *tx).await?;
            sqlx::query("delete from timelapse_frames where clip_id=$1")
                .bind(id)
                .execute(&mut *tx)
                .await?;
        }
        Err(message) => {
            // Keep failed encoder inputs. A changed file, however, must be
            // re-listed and explicitly reviewed, never silently substituted.
            sqlx::query(
                "update timelapses set state='failed',error=$2,
                   selected_file=case when $2='recording_changed' then null else selected_file end,
                   confirmed_end=confirmed_end and $2<>'recording_changed'
                 where id=$1 and state='processing'",
            )
            .bind(id)
            .bind(message)
            .execute(&mut *tx)
            .await?;
        }
    }
    tx.commit().await
}

pub(super) async fn edit(
    pool: &PgPool,
    clip: Uuid,
    id: Uuid,
    replace: bool,
    result: Result<Movie, &'static str>,
) -> sqlx::Result<()> {
    let movie = match result {
        Ok(movie) => movie,
        Err(message) => {
            sqlx::query(
                "update timelapse_renders set state='failed',error=$2,music=null where id=$1",
            )
            .bind(id)
            .bind(message)
            .execute(pool)
            .await?;
            return Ok(());
        }
    };
    let mut tx = pool.begin().await?;
    sqlx::query("select id from timelapses where id=$1 for update")
        .bind(clip)
        .execute(&mut *tx)
        .await?;
    let removed =
        sqlx::query("delete from timelapse_renders where id=$1 and clip_id=$2 and state='running'")
            .bind(id)
            .bind(clip)
            .execute(&mut *tx)
            .await?;
    if removed.rows_affected() == 0 {
        // Cancellation won the race with the encoder, or a new edit replaced it.
        return Ok(());
    }
    let sql = if replace {
        "update timelapses set video=$2,duration=$3,kind='edited',revision=gen_random_uuid() where id=$1"
    } else {
        "insert into timelapses(job_id,printer_id,printer_name,name,kind,state,layers,video,duration,incomplete)
         select job_id,printer_id,printer_name,name || ' · Edit','edited','ready',layers,$2,$3,incomplete
         from timelapses where id=$1"
    };
    sqlx::query(sql)
        .bind(clip)
        .bind(movie.bytes)
        .bind(movie.duration)
        .execute(&mut *tx)
        .await?;
    tx.commit().await
}
