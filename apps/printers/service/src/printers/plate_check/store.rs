//! All reference changes serialize on the printer. A read sees the area and photos
//! from one revision, but never holds a connection while waiting for a camera.
use axum::http::StatusCode;
use sea_query::{
    Asterisk, Expr, ExprTrait, Func, LockType, Order, PostgresQueryBuilder, Query,
    SubQueryStatement,
};
use sea_query_sqlx::SqlxBinder;
use sqlx::{AssertSqlSafe, PgConnection, PgTransaction};
use uuid::Uuid;

use super::{Area, Calibration};
use crate::error::{ApiError, ApiResult, internal};
use crate::postgres::uuid;

const PRINTERS: &str = "printers";
const REFERENCES: &str = "plate_references";
// Additional references increase comparison work for each camera image.
const REFERENCE_LIMIT: i64 = 5;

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
    let trigger = Expr::case(Expr::col("protocol").eq("bambu"), "preparation").case(
        Expr::col("protocol")
            .eq("moonraker")
            .and(Expr::col("model").eq("snapmaker-u1")),
        "review",
    );
    let (sql, args) = Query::select()
        .columns(["name", "pre_print_enabled", "still_revision"])
        .expr_as(Expr::col("plate_check_revision"), "revision")
        .expr_as(Expr::col("plate_check_area"), "area")
        .expr_as(trigger, "trigger")
        .expr_as(
            Func::coalesce([Expr::col("camera_rotation"), Expr::val(0_i16)]),
            "rotation",
        )
        .from(PRINTERS)
        .and_where(Expr::col("id").eq(id))
        .and_where(Expr::col("address").is_not_null())
        .lock(LockType::Share)
        .build_sqlx(PostgresQueryBuilder);
    let mut settings: Calibration = sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_one(&mut *db)
        .await?;
    let (sql, args) = Query::select()
        .columns(["id", "name", "image"])
        .from(REFERENCES)
        .and_where(Expr::col("printer_id").eq(id))
        .order_by_columns([("name", Order::Asc), ("id", Order::Asc)])
        .build_sqlx(PostgresQueryBuilder);
    settings.references = sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_all(db)
        .await?;
    Ok(settings)
}

pub(super) async fn verify(db: &mut PgConnection, id: Uuid, revision: Uuid) -> ApiResult<()> {
    let (sql, args) = Query::select()
        .column("plate_check_revision")
        .from(PRINTERS)
        .and_where(Expr::col("id").eq(id))
        .and_where(Expr::col("address").is_not_null())
        .lock(LockType::Update)
        .build_sqlx(PostgresQueryBuilder);
    let current: Uuid = sqlx::query_scalar_with(AssertSqlSafe(sql), args)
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
            add_reference(&mut tx, id, name, image).await?;
            Some(area)
        }
        Update::Remove(reference) => {
            remove_reference(&mut tx, id, reference).await?;
            None
        }
    };
    let area = area
        .map(serde_json::to_value)
        .transpose()
        .map_err(|error| ApiError::internal("save plate area", error))?;
    let references = Query::select()
        .expr(Expr::val(true))
        .from(REFERENCES)
        .and_where(Expr::col("printer_id").eq(id))
        .to_owned();
    let enabled = Expr::from(Func::coalesce([
        Expr::val(enabled),
        Expr::col("pre_print_enabled"),
    ]))
    .and(Expr::exists(references));
    let (sql, args) = Query::update()
        .table(PRINTERS)
        .value(
            "plate_check_area",
            Func::coalesce([Expr::val(area), Expr::col("plate_check_area")]),
        )
        .value("pre_print_enabled", enabled)
        .value("plate_check_revision", uuid())
        .and_where(Expr::col("id").eq(id))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut *tx)
        .await
        .map_err(internal("save plate area"))?;
    let settings = load(&mut tx, id).await.map_err(read_error)?;
    tx.commit()
        .await
        .map_err(internal("commit plate calibration"))?;
    Ok(settings)
}

async fn add_reference(
    db: &mut PgConnection,
    id: Uuid,
    name: String,
    image: Vec<u8>,
) -> ApiResult<()> {
    let count = Query::select()
        .expr(Expr::col(Asterisk).count())
        .from(REFERENCES)
        .and_where(Expr::col("printer_id").eq(id))
        .to_owned();
    let (sql, args) = Query::insert()
        .into_table(REFERENCES)
        .columns(["printer_id", "name", "image"])
        .select_from(
            Query::select()
                .exprs([Expr::val(id), Expr::val(name), Expr::val(image)])
                .and_where(Expr::from(SubQueryStatement::from(count)).lt(REFERENCE_LIMIT))
                .to_owned(),
        )
        .expect("each reference column has one value")
        .build_sqlx(PostgresQueryBuilder);
    let insert = sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(db)
        .await
        .map_err(internal("add plate reference"))?;
    if insert.rows_affected() == 0 {
        return Err(ApiError::Refused("reference_limit"));
    }
    Ok(())
}

async fn remove_reference(db: &mut PgConnection, id: Uuid, reference: Uuid) -> ApiResult<()> {
    let (sql, args) = Query::delete()
        .from_table(REFERENCES)
        .and_where(Expr::col("printer_id").eq(id))
        .and_where(Expr::col("id").eq(reference))
        .build_sqlx(PostgresQueryBuilder);
    let delete = sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(db)
        .await
        .map_err(internal("remove plate reference"))?;
    if delete.rows_affected() == 0 {
        return Err(ApiError::Status(StatusCode::NOT_FOUND));
    }
    Ok(())
}

#[cfg(unix)]
pub(super) async fn enabled(db: &mut PgConnection, printer: Uuid) -> sqlx::Result<bool> {
    let (sql, args) = Query::select()
        .column("pre_print_enabled")
        .from(PRINTERS)
        .and_where(Expr::col("id").eq(printer))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_one(db)
        .await
}

#[cfg(unix)]
pub(super) async fn current(
    db: &mut PgConnection,
    printer: Uuid,
    revision: Uuid,
) -> sqlx::Result<bool> {
    let (sql, args) = Query::select()
        .expr(Expr::col("pre_print_enabled").and(Expr::col("plate_check_revision").eq(revision)))
        .from(PRINTERS)
        .and_where(Expr::col("id").eq(printer))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_scalar_with(AssertSqlSafe(sql), args)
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
    let active_job = Query::select()
        .expr(Expr::val(true))
        .from("jobs")
        .and_where(Expr::col("id").eq(job))
        .and_where(Expr::col("printer_id").eq(printer))
        .and_where(Expr::col("observed_binding").eq(binding))
        .and_where(Expr::col("ended_at").is_null())
        .to_owned();
    let (sql, args) = Query::update()
        .table(PRINTERS)
        .value("preparation_job", job)
        .value("preparation_result", "checking")
        .and_where(Expr::col("id").eq(printer))
        .and_where(Expr::col("connection_revision").eq(binding))
        .and_where(Expr::col("plate_check_revision").eq(revision))
        .and_where(Expr::col("pre_print_enabled"))
        .and_where(Expr::exists(active_job))
        .returning(Query::returning().expr(Expr::col("preparation_job").is_not_null()))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_optional(db)
        .await
        .map(Option::unwrap_or_default)
}

pub(super) async fn publish(
    pool: &sqlx::PgPool,
    printer: Uuid,
    binding: Uuid,
    job: Uuid,
    revision: Uuid,
    advisory: super::PlateAdvisory,
) -> sqlx::Result<()> {
    // The database text uses the same snake-case names as the API advisory.
    let serde_json::Value::String(advisory) =
        serde_json::to_value(advisory).map_err(|error| sqlx::Error::Encode(error.into()))?
    else {
        return Err(sqlx::Error::protocol("plate advisory is not text"));
    };
    let (sql, args) = Query::update()
        .table(PRINTERS)
        .value("preparation_result", advisory)
        .and_where(Expr::col("id").eq(printer))
        .and_where(Expr::col("connection_revision").eq(binding))
        .and_where(Expr::col("preparation_job").eq(job))
        .and_where(Expr::col("plate_check_revision").eq(revision))
        .and_where(Expr::col("pre_print_enabled"))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(pool)
        .await?;
    Ok(())
}
