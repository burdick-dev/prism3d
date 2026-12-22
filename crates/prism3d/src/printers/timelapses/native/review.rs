use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    routing::post,
};
use serde::Deserialize;
use uuid::Uuid;

use crate::{
    app::AppState,
    error::{ApiError, ApiResult, internal},
    permissions::admin_write,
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
    let mut tx = admin_write(&state, &headers).await?;
    // Only an opaque choice from this clip's stable listing. No supplied
    // filenames, paths, addresses or credentials are accepted.
    let saved = sqlx::query(
        "update timelapses set selected_file=(select f - 'id' from jsonb_array_elements(choices) f
          where f->>'id'=$2),state='processing',choices='[]',error=null where id=$1 and state='review'
          and exists(select from jsonb_array_elements(choices) f where f->>'id'=$2)"
    ).bind(id).bind(selection.choice_id.to_string()).execute(&mut *tx)
        .await.map_err(internal("select timelapse recording"))?;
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
    let mut tx = admin_write(&state, &headers).await?;
    let saved = sqlx::query(
        "update timelapses set state=case when kind='bambu' and selected_file is null
           then 'capturing' else 'processing' end, error=null, attempts=0,available_at=now()
         where id=$1 and state='failed' and (kind='bambu' or frame_bytes>0)",
    )
    .bind(id)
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
