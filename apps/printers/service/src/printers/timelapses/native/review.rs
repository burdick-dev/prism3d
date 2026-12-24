use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    routing::post,
};
use sea_query::{
    CaseStatement, Expr, ExprTrait, Func, PostgresQueryBuilder, Query, extension::postgres::PgExpr,
};
use sea_query_sqlx::SqlxBinder;
use serde::Deserialize;
use sqlx::AssertSqlSafe;
use uuid::Uuid;

use super::empty_choices;
use crate::{
    app::AppState,
    error::{ApiError, ApiResult, internal},
};

pub(in crate::printers::timelapses) fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/printers/timelapses/{id}/attach", post(attach))
        .route("/api/printers/timelapses/{id}/retry", post(retry))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Selection {
    choice_id: Uuid,
}

async fn attach(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(selection): Json<Selection>,
) -> ApiResult<StatusCode> {
    let (mut tx, _grant) = state.admin_write(&headers).await?;
    // Only an opaque choice from this clip's stable listing. No supplied
    // filenames, paths, addresses or credentials are accepted.
    let mut matches = Query::select()
        .from_function(
            Func::cust("jsonb_array_elements").arg(Expr::col("choices")),
            "f",
        )
        .and_where(
            Expr::col("f")
                .cast_json_field("id")
                .eq(selection.choice_id.to_string()),
        )
        .take();
    let selected = matches.clone().expr(Expr::col("f").sub("id")).take();
    let (sql, args) = Query::update()
        .table("timelapses")
        .value("selected_file", Expr::from(selected))
        .value("state", "processing")
        .value("choices", empty_choices())
        .value("error", None::<String>)
        .and_where(Expr::col("id").eq(id))
        .and_where(Expr::col("state").eq("review"))
        .and_where(Expr::exists(matches.expr(1).take()))
        .build_sqlx(PostgresQueryBuilder);
    let saved = sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut *tx)
        .await
        .map_err(internal("select timelapse recording"))?;
    if saved.rows_affected() == 0 {
        return Err(ApiError::Conflict("choice_changed"));
    }
    tx.commit()
        .await
        .map_err(internal("save timelapse selection"))?;
    Ok(StatusCode::ACCEPTED)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Retry {}

async fn retry(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(_): Json<Retry>,
) -> ApiResult<StatusCode> {
    let (mut tx, _grant) = state.admin_write(&headers).await?;
    let native = Expr::col("kind").eq("bambu");
    let next = CaseStatement::new()
        .case(
            native.clone().and(Expr::col("selected_file").is_null()),
            "capturing",
        )
        .finally("processing");
    let (sql, args) = Query::update()
        .table("timelapses")
        .value("state", next)
        .value("error", None::<String>)
        .value("attempts", 0)
        .value("available_at", Expr::current_timestamp())
        .and_where(Expr::col("id").eq(id))
        .and_where(Expr::col("state").eq("failed"))
        .and_where(native.or(Expr::col("frame_bytes").gt(0_i64)))
        .build_sqlx(PostgresQueryBuilder);
    let saved = sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut *tx)
        .await
        .map_err(internal("retry timelapse"))?;
    if saved.rows_affected() == 0 {
        return Err(ApiError::Conflict("no_recording"));
    }
    tx.commit()
        .await
        .map_err(internal("retry timelapse commit"))?;
    Ok(StatusCode::ACCEPTED)
}
