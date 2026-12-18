//! A spool's tags through the Spoolman-compatible API (ADR 0014), the same tags the app shows. A
//! tag linked here is an NFC tag, through the public filament API's add a tag, kept as Spoolman
//! keeps a UID: without separators, in capitals. A Bambu Lab RFID tag is linked by the printer
//! that reads it. Any tag but the spool's own label can be taken off.

use axum::Json;
use axum::body::Bytes;
use axum::extract::Path;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::response::Response;
use filament::import::plan::tag_key;
use serde_json::Value;
use serde_json::json;

use super::form::Fields;
use super::form::answered;
use super::form::object;
use super::message;
use super::shape::time;
use super::spools::found;
use super::spools::invalid;
use super::spools::number;
use crate::AppState;
use crate::Failure;
use crate::public_api::spool_reads;
use crate::tags;

/// A UID as Spoolman keeps it: its separators taken out, in capitals.
fn normal(uid: &str) -> String {
    uid.chars()
        .filter(|c| !matches!(c, ':' | '-' | '_') && !c.is_whitespace())
        .collect::<String>()
        .to_uppercase()
}

/// The UID a link sends, or Spoolman's answer to one it would refuse.
fn uid(fields: &Fields) -> Result<String, Response> {
    match fields.get("uid") {
        Some(Value::String(uid)) if !uid.is_empty() && uid.chars().count() <= 128 => {
            Ok(normal(uid))
        }
        Some(Value::String(uid)) => Err(invalid(
            json!(["body", "uid"]),
            "string_too_long",
            "String should have between 1 and 128 characters",
            json!(uid),
        )),
        Some(other) => Err(invalid(
            json!(["body", "uid"]),
            "string_type",
            "Input should be a valid string",
            other.clone(),
        )),
        None => Err(invalid(
            json!(["body", "uid"]),
            "missing",
            "Field required",
            Value::Object(fields.clone()),
        )),
    }
}

/// Links an NFC tag to the spool, and answers the tag.
pub async fn link(
    State(state): State<AppState>,
    Path(id): Path<String>,
    body: Bytes,
) -> Result<Response, Failure> {
    let number = match number(&id) {
        Ok(number) => number,
        Err(refused) => return Ok(refused),
    };
    let uid = match object(&body).and_then(|fields| uid(&fields)) {
        Ok(uid) => uid,
        Err(refused) => return Ok(refused),
    };
    let code = match found(&state.pool, number).await? {
        Ok((code, _)) => code,
        Err(not_found) => return Ok(not_found),
    };
    let id = match tags::add_nfc(&state, &code, &uid).await {
        Ok(id) => id,
        Err(Failure::Conflict(text)) => return taken(&state, &uid, &text).await,
        Err(failure) => return answered(failure),
    };
    let added: chrono::DateTime<chrono::Utc> =
        sqlx::query_scalar("select created_at from spool_tags where id = $1")
            .bind(id)
            .fetch_one(&state.pool)
            .await?;
    let tag = json!({ "uid": uid, "format": "nfc", "added": time(added) });
    Ok((StatusCode::CREATED, Json(tag)).into_response())
}

/// A tag that can't be linked: on another spool, named with its number as Spoolman names it, or
/// a spool that is used up.
async fn taken(state: &AppState, uid: &str, text: &str) -> Result<Response, Failure> {
    let holder: Option<i64> = sqlx::query_scalar(
        "select s.number from spool_tags t join spools s on s.id = t.spool_id \
         where t.kind = 'nfc' and t.released_at is null \
         and upper(regexp_replace(t.value, '[^A-Za-z0-9]', '', 'g')) = $1 limit 1",
    )
    .bind(tag_key(uid))
    .fetch_optional(&state.pool)
    .await?;
    let mut answer = json!({ "message": text });
    if let Some(holder) = holder {
        answer["spool_id"] = json!(holder);
    }
    Ok((StatusCode::CONFLICT, Json(answer)).into_response())
}

/// Takes a tag off the spool.
pub async fn unlink(
    State(state): State<AppState>,
    Path((id, uid)): Path<(String, String)>,
) -> Result<Response, Failure> {
    let number = match number(&id) {
        Ok(number) => number,
        Err(refused) => return Ok(refused),
    };
    let code = match found(&state.pool, number).await? {
        Ok((code, _)) => code,
        Err(not_found) => return Ok(not_found),
    };
    let key = tag_key(&uid);
    if key == tag_key(&code) {
        return Ok(message(
            StatusCode::BAD_REQUEST,
            "A spool's own label stays on it.",
        ));
    }
    let reads = spool_reads::read(&state.pool, std::slice::from_ref(&code)).await?;
    let tag = reads
        .iter()
        .flat_map(|read| &read.tags)
        .find(|tag| tag_key(&tag.value) == key);
    let Some(tag) = tag else {
        return Ok(message(
            StatusCode::NOT_FOUND,
            "This spool has no such tag.",
        ));
    };
    match tags::take_off(&state, &code, tag.id).await {
        Ok(()) => Ok(StatusCode::NO_CONTENT.into_response()),
        Err(failure) => answered(failure),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fields(value: Value) -> Fields {
        match value {
            Value::Object(fields) => fields,
            _ => unreachable!(),
        }
    }

    #[test]
    fn a_uid_is_kept_as_spoolman_keeps_one() {
        assert_eq!(normal("04:a2-b3_c4 d5"), "04A2B3C4D5");
        let sent = fields(json!({ "uid": "04:a2:b3", "format": "ntag" }));
        assert_eq!(uid(&sent).ok().as_deref(), Some("04A2B3"));
        for wrong in [json!({}), json!({ "uid": 4 }), json!({ "uid": "" })] {
            let refused = uid(&fields(wrong.clone())).expect_err("refused");
            assert_eq!(
                refused.status(),
                StatusCode::UNPROCESSABLE_ENTITY,
                "{wrong}"
            );
        }
    }
}
