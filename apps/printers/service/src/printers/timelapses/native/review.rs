use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    routing::post,
};
use sea_query::{CaseStatement, Expr, ExprTrait, Func, Query};
use serde::Deserialize;
use uuid::Uuid;

use super::super::dialect;
use super::empty_choices;
use crate::{
    app::AppState,
    database::{Engine, Transaction, query_tx},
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
    if !select_recording(&mut tx, id, selection.choice_id)
        .await
        .map_err(internal("select timelapse recording"))?
    {
        return Err(ApiError::Conflict("choice_changed"));
    }
    tx.commit()
        .await
        .map_err(internal("save timelapse selection"))?;
    Ok(StatusCode::ACCEPTED)
}

async fn select_recording(tx: &mut Transaction<'_>, id: Uuid, choice: Uuid) -> sqlx::Result<bool> {
    // Only an opaque choice from this clip's stable listing. No supplied
    // filenames, paths, addresses or credentials are accepted.
    let engine = tx.engine();
    let recording = match engine {
        Engine::Postgres => Expr::col("f").sub("id"),
        Engine::Sqlite => Func::cust("json_remove")
            .args([Expr::col(("f", "value")), Expr::val("$.id")])
            .into(),
    };
    let mut matches = Query::select()
        .from_function(
            Func::cust(dialect::choice_entries(engine)).arg(Expr::col("choices")),
            "f",
        )
        .and_where(dialect::choice_text(engine, "f", "id").eq(choice.to_string()))
        .take();
    let selected = matches.clone().expr(recording).take();
    let stmt = Query::update()
        .table("timelapses")
        .value("selected_file", Expr::from(selected))
        .value("state", "processing")
        .value("choices", empty_choices())
        .value("error", None::<String>)
        .and_where(Expr::col("id").eq(id))
        .and_where(Expr::col("state").eq("review"))
        .and_where(Expr::exists(matches.expr(1).take()))
        .take();
    Ok(query_tx!(tx, stmt, query_with, execute)?.rows_affected() != 0)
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
    let stmt = Query::update()
        .table("timelapses")
        .value("state", next)
        .value("error", None::<String>)
        .value("attempts", 0)
        .value("available_at", tx.now())
        .and_where(Expr::col("id").eq(id))
        .and_where(Expr::col("state").eq("failed"))
        .and_where(native.or(Expr::col("frame_bytes").gt(0_i64)))
        .take();
    let saved =
        query_tx!(&mut tx, stmt, query_with, execute).map_err(internal("retry timelapse"))?;
    if saved.rows_affected() == 0 {
        return Err(ApiError::Conflict("no_recording"));
    }
    tx.commit()
        .await
        .map_err(internal("retry timelapse commit"))?;
    Ok(StatusCode::ACCEPTED)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::query_pool;
    use crate::printers::timelapses::fixtures;
    use crate::test_database::Database;
    use serde_json::{Value, json};
    use sqlx::types::Json as StoredJson;

    #[tokio::test]
    async fn only_a_current_opaque_choice_can_select_its_saved_recording() {
        let db = Database::new().await;
        let (clip, _) = fixtures::clip(&db.pool, b"original").await;
        let first = Uuid::new_v4();
        let second = Uuid::new_v4();
        let stmt = Query::update()
            .table("timelapses")
            .value("state", "review")
            .value(
                "choices",
                json!([
                    {"id": first, "name": "first.avi", "size": 42, "modified": 101},
                    {"id": second, "name": "second.avi", "size": 1190, "modified": null}
                ]),
            )
            .and_where(Expr::col("id").eq(clip))
            .take();
        query_pool!(&db.pool, stmt, query_with, execute).unwrap();
        let mut tx = db.pool.begin().await.unwrap();
        assert!(
            !select_recording(&mut tx, clip, Uuid::new_v4())
                .await
                .unwrap()
        );
        assert!(select_recording(&mut tx, clip, second).await.unwrap());
        assert!(!select_recording(&mut tx, clip, first).await.unwrap());
        tx.commit().await.unwrap();

        let stmt = Query::select()
            .columns(["state", "selected_file", "choices"])
            .from("timelapses")
            .take();
        let (state, recording, remaining): (String, StoredJson<Value>, StoredJson<Vec<Value>>) =
            query_pool!(&db.pool, stmt, query_as_with, fetch_one).unwrap();
        assert_eq!(state, "processing");
        assert_eq!(
            recording.0,
            json!({"name": "second.avi", "size": 1190, "modified": null})
        );
        assert!(remaining.0.is_empty());
    }
}
