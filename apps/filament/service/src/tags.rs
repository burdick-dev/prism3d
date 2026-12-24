//! A spool's NFC tags, typed by hand on its page (#123 step 5.5.6; Figma Tags 143:2366 and Add a
//! tag), and removing any of its tags (step 7; Figma 267:2717). An RFID tag is linked from a
//! printer's slot (`rfid_tags`). Each change goes into the spool's history and answers with the
//! spool.

use axum::Json;
use axum::extract::Path;
use axum::extract::State;
use axum::extract::rejection::JsonRejection;
use axum::response::Response;
use filament::spool_code::SpoolCode;
use sea_query::{Expr, ExprTrait, PostgresQueryBuilder, Query};
use sea_query_sqlx::SqlxBinder;
use serde::Deserialize;
use serde_json::json;
use sqlx::AssertSqlSafe;
use uuid::Uuid;

use crate::AppState;
use crate::Failure;
use crate::finishing;
use crate::history;
use crate::tag_links::link_tag;

#[derive(Debug, Deserialize)]
pub struct NewTag {
    /// The tag's ID as the person or a USB reader typed it.
    value: String,
}

/// Links an NFC tag to the spool. A tag still on another spool is refused.
pub async fn add(
    State(state): State<AppState>,
    Path(code): Path<SpoolCode>,
    form: Result<Json<NewTag>, JsonRejection>,
) -> Result<Response, Failure> {
    let Json(form) = form?;
    add_nfc(&state, &code, &form.value).await?;
    finishing::answer(&state, &code).await
}

/// Links the NFC tag `value` to the spool `code`, for the app and the public API alike, and
/// answers the tag's id.
pub async fn add_nfc(state: &AppState, code: &str, value: &str) -> Result<Uuid, Failure> {
    let value = value.trim();
    if value.is_empty() {
        return Err(Failure::Refused("Type the tag's ID.".to_string()));
    }
    let mut change = state.pool.begin().await?;
    let spool = history::current(&mut change, code).await?;
    spool.in_use()?;
    let id = link_tag(&mut change, spool.id, "nfc", value).await?;
    let detail = json!({ "kind": "nfc", "value": value });
    history::record(&mut change, spool.id, "tag_added", detail).await?;
    change.commit().await?;
    Ok(id)
}

/// Takes an NFC or RFID tag off the spool, such as a mistyped ID, a tag peeled off or an RFID tag
/// linked to the wrong spool, so another spool can have it. Its history keeps that it had it.
pub async fn remove(
    State(state): State<AppState>,
    Path((code, id)): Path<(SpoolCode, Uuid)>,
) -> Result<Response, Failure> {
    take_off(&state, &code, id).await?;
    finishing::answer(&state, &code).await
}

/// Takes the tag `id` off the spool `code`, for the app and the public API alike.
pub async fn take_off(state: &AppState, code: &str, id: Uuid) -> Result<(), Failure> {
    let mut change = state.pool.begin().await?;
    let spool = history::current(&mut change, code).await?;
    let removed = delete_tag(&mut change, spool.id, id).await?;
    let (kind, value) =
        removed.ok_or_else(|| Failure::NotFound("This spool has no such tag.".to_string()))?;
    let detail = json!({ "kind": kind, "value": value });
    history::record(&mut change, spool.id, "tag_removed", detail).await?;
    change.commit().await?;
    Ok(())
}

async fn delete_tag(
    change: &mut history::Change<'_>,
    spool: Uuid,
    id: Uuid,
) -> sqlx::Result<Option<(String, String)>> {
    let (sql, args) = Query::delete()
        .from_table("spool_tags")
        .and_where(Expr::col("id").eq(id))
        .and_where(Expr::col("spool_id").eq(spool))
        .returning(Query::returning().columns(["kind", "value"]))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_optional(&mut **change)
        .await
}
