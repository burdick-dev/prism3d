//! A spool's NFC tags, typed by hand on its page (#123 step 5.5.6; Figma Tags 143:2366 and Add a
//! tag). Bambu RFID tags are linked by the AMS (step 7), so only NFC tags are added or removed
//! here. Each change goes into the spool's history and answers with the spool.

use axum::Json;
use axum::extract::Path;
use axum::extract::State;
use axum::extract::rejection::JsonRejection;
use axum::response::Response;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::AppState;
use crate::Failure;
use crate::finishing;
use crate::history;
use crate::spools::link_nfc_tag;

#[derive(Debug, Deserialize)]
pub struct NewTag {
    /// The tag's ID as the person or a USB reader typed it.
    value: String,
}

/// Links an NFC tag to the spool. A tag still on another spool is refused.
pub async fn add(
    State(state): State<AppState>,
    Path(number): Path<i64>,
    form: Result<Json<NewTag>, JsonRejection>,
) -> Result<Response, Failure> {
    let Json(form) = form?;
    let value = form.value.trim();
    if value.is_empty() {
        return Err(Failure::Refused("Type the tag's ID.".to_string()));
    }
    let mut change = state.pool.begin().await?;
    let spool = history::current(&mut change, number).await?;
    spool.in_use()?;
    link_nfc_tag(&mut change, spool.id, value).await?;
    let detail = json!({ "kind": "nfc", "value": value });
    history::record(&mut change, spool.id, "tag_added", detail).await?;
    change.commit().await?;
    finishing::answer(&state, number).await
}

/// Takes an NFC tag off the spool, such as a mistyped ID or a tag peeled off, so another spool
/// can have it.
pub async fn remove(
    State(state): State<AppState>,
    Path((number, id)): Path<(i64, Uuid)>,
) -> Result<Response, Failure> {
    let mut change = state.pool.begin().await?;
    let spool = history::current(&mut change, number).await?;
    let value: Option<String> = sqlx::query_scalar(
        "delete from spool_tags where id = $1 and spool_id = $2 and kind = 'nfc' returning value",
    )
    .bind(id)
    .bind(spool.id)
    .fetch_optional(&mut *change)
    .await?;
    let value =
        value.ok_or_else(|| Failure::NotFound("This spool has no such NFC tag.".to_string()))?;
    let detail = json!({ "kind": "nfc", "value": value });
    history::record(&mut change, spool.id, "tag_removed", detail).await?;
    change.commit().await?;
    finishing::answer(&state, number).await
}
