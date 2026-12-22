//! All reference changes serialize on the printer. A read sees the area and photos
//! from one revision, but never holds a connection while waiting for a camera.
use axum::http::StatusCode;
use sqlx::{PgConnection, PgTransaction};
use uuid::Uuid;

use super::{Area, Calibration};
use crate::error::{ApiError, ApiResult, internal};

pub(super) async fn read(mut tx: PgTransaction<'_>, id: Uuid) -> ApiResult<Calibration> {
    let settings = load(&mut tx, id).await.map_err(read_error)?;
    tx.commit().await.map_err(internal("read plate check"))?;
    Ok(settings)
}

fn read_error(error: sqlx::Error) -> ApiError {
    match error {
        sqlx::Error::RowNotFound => ApiError::Status(StatusCode::NOT_FOUND),
        other => ApiError::internal("plate calibration", other),
    }
}

pub(super) async fn load(db: &mut PgConnection, id: Uuid) -> sqlx::Result<Calibration> {
    let mut settings = sqlx::query_as::<_, Calibration>(
        "select name, plate_check_revision as revision, plate_check_area as area,
                case when protocol='bambu' then 'preparation'
                     when protocol='moonraker' and model='snapmaker-u1' then 'review' end as trigger,
                pre_print_enabled,
                still_revision, coalesce(camera_rotation,0::smallint) as rotation
         from printers where id=$1 and address is not null for share",
    )
    .bind(id)
    .fetch_one(&mut *db)
    .await?;
    settings.references = sqlx::query_as(
        "select id,name,image from plate_references where printer_id=$1 order by name,id",
    )
    .bind(id)
    .fetch_all(db)
    .await?;
    Ok(settings)
}

pub(super) async fn verify(db: &mut PgConnection, id: Uuid, revision: Uuid) -> ApiResult<()> {
    let current = sqlx::query_scalar::<_, Uuid>(
        "select plate_check_revision from printers where id=$1 and address is not null for update",
    )
    .bind(id)
    .fetch_optional(db)
    .await
    .map_err(internal("verify calibration"))?
    .ok_or(ApiError::Status(StatusCode::NOT_FOUND))?;
    if current != revision {
        return Err(ApiError::Conflict("calibration_changed"));
    }
    Ok(())
}

pub(super) enum Update {
    Automatic(bool),
    Area(Area),
    Add(Area, String, Vec<u8>),
    Remove(Uuid),
}

pub(super) async fn save(
    mut tx: PgTransaction<'_>,
    id: Uuid,
    revision: Uuid,
    update: Update,
) -> ApiResult<Calibration> {
    verify(&mut tx, id, revision).await?;
    let mut enabled = None;
    let area = match update {
        Update::Automatic(value) => {
            let settings = load(&mut tx, id).await.map_err(read_error)?;
            if value
                && (settings.trigger.is_none()
                    || settings.area.is_none()
                    || settings.references.is_empty())
            {
                return Err(ApiError::Refused("calibration_required"));
            }
            enabled = Some(value);
            None
        }
        Update::Area(area) => Some(area),
        Update::Add(area, name, image) => {
            let insert = sqlx::query(
                "insert into plate_references (printer_id,name,image)
                 select $1,$2,$3 where (select count(*) from plate_references where printer_id=$1)<5",
            )
            .bind(id)
            .bind(name)
            .bind(image)
            .execute(&mut *tx)
            .await
            .map_err(internal("add plate reference"))?;
            if insert.rows_affected() == 0 {
                return Err(ApiError::Refused("reference_limit"));
            }
            Some(area)
        }
        Update::Remove(reference) => {
            let delete = sqlx::query("delete from plate_references where printer_id=$1 and id=$2")
                .bind(id)
                .bind(reference)
                .execute(&mut *tx)
                .await
                .map_err(internal("remove plate reference"))?;
            if delete.rows_affected() == 0 {
                return Err(ApiError::Status(StatusCode::NOT_FOUND));
            }
            None
        }
    };
    sqlx::query(
        "update printers set plate_check_area=coalesce($2,plate_check_area),
         pre_print_enabled=coalesce($3,pre_print_enabled)
            and exists(select from plate_references where printer_id=$1),
         plate_check_revision=gen_random_uuid() where id=$1",
    )
    .bind(id)
    .bind(area.map(sqlx::types::Json))
    .bind(enabled)
    .execute(&mut *tx)
    .await
    .map_err(internal("save plate area"))?;
    let settings = load(&mut tx, id).await.map_err(read_error)?;
    tx.commit()
        .await
        .map_err(internal("commit plate calibration"))?;
    Ok(settings)
}

#[cfg(unix)]
pub(super) async fn enabled(db: &mut PgConnection, printer: Uuid) -> sqlx::Result<bool> {
    sqlx::query_scalar("select pre_print_enabled from printers where id=$1")
        .bind(printer)
        .fetch_one(db)
        .await
}

#[cfg(unix)]
pub(super) async fn current(
    db: &mut PgConnection,
    printer: Uuid,
    revision: Uuid,
) -> sqlx::Result<bool> {
    sqlx::query_scalar(
        "select pre_print_enabled and plate_check_revision=$2 from printers where id=$1",
    )
    .bind(printer)
    .bind(revision)
    .fetch_one(db)
    .await
}

pub(super) async fn claim(
    db: &mut PgConnection,
    printer: Uuid,
    binding: Uuid,
    job: Uuid,
    revision: Uuid,
) -> sqlx::Result<bool> {
    sqlx::query_scalar(
        "update printers set preparation_job=$3, preparation_result='checking'
         where id=$1 and connection_revision=$2 and plate_check_revision=$4 and pre_print_enabled
           and exists(select from jobs where id=$3 and printer_id=$1 and observed_binding=$2 and ended_at is null)
         returning preparation_job is not null",
    )
    .bind(printer)
    .bind(binding)
    .bind(job)
    .bind(revision)
    .fetch_optional(db)
    .await.map(Option::unwrap_or_default)
}

pub(super) async fn publish(
    pool: &sqlx::PgPool,
    printer: Uuid,
    binding: Uuid,
    job: Uuid,
    revision: Uuid,
    advisory: super::PlateAdvisory,
) -> sqlx::Result<()> {
    sqlx::query(
        "update printers set preparation_result=$5 where id=$1 and connection_revision=$2
        and preparation_job=$3 and plate_check_revision=$4 and pre_print_enabled",
    )
    .bind(printer)
    .bind(binding)
    .bind(job)
    .bind(revision)
    .bind(advisory)
    .execute(pool)
    .await?;
    Ok(())
}
