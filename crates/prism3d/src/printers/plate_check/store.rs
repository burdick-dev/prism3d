//! All reference changes serialize on the printer. A read sees the area and photos
//! from one revision, but never holds a connection while waiting for a camera.
use axum::http::StatusCode;
use sqlx::{PgConnection, PgTransaction};
use uuid::Uuid;

use super::{Area, Calibration};
use crate::error::{ApiError, ApiResult, internal};

pub(super) async fn read(mut tx: PgTransaction<'_>, id: Uuid) -> ApiResult<Calibration> {
    let settings = load(&mut tx, id).await?;
    tx.commit().await.map_err(internal("read plate check"))?;
    Ok(settings)
}

async fn load(db: &mut PgConnection, id: Uuid) -> ApiResult<Calibration> {
    let mut settings = sqlx::query_as::<_, Calibration>(
        "select name, plate_check_revision as revision, plate_check_area as area,
                still_revision, coalesce(camera_rotation,0::smallint) as rotation
         from printers where id=$1 and address is not null for share",
    )
    .bind(id)
    .fetch_optional(&mut *db)
    .await
    .map_err(internal("plate check printer"))?
    .ok_or(ApiError::Status(StatusCode::NOT_FOUND))?;
    settings.references = sqlx::query_as(
        "select id,name,image from plate_references where printer_id=$1 order by name,id",
    )
    .bind(id)
    .fetch_all(db)
    .await
    .map_err(internal("plate references"))?;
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
    let area = match update {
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
         plate_check_revision=gen_random_uuid() where id=$1",
    )
    .bind(id)
    .bind(area.map(sqlx::types::Json))
    .execute(&mut *tx)
    .await
    .map_err(internal("save plate area"))?;
    let settings = load(&mut tx, id).await?;
    tx.commit()
        .await
        .map_err(internal("commit plate calibration"))?;
    Ok(settings)
}
