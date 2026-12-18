//! Taking filament off a spool through the Spoolman-compatible API (ADR 0014): `PUT
//! /spool/{spool_id}/use`, as Moonraker and OctoPrint-Spoolman send it. It is the public API's
//! usage report with no print and no report id, recorded against the allowlist entry that sent it.
//! Nothing in the request lets a repeat be recognized, so a `use` sent again is taken off again.

use axum::Extension;
use axum::Json;
use axum::body::Bytes;
use axum::extract::Path;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::response::Response;
use serde_json::Value;
use serde_json::json;

use super::Admitted;
use super::message;
use super::spools::found;
use super::spools::invalid;
use super::spools::number;
use crate::AppState;
use crate::Failure;
use crate::client_usage;
use crate::client_usage::Amount;
use crate::client_usage::Report;
use crate::client_usage::Reporter;

/// Takes `use_weight` grams or `use_length` millimeters off the spool, and answers the spool.
pub async fn take(
    State(state): State<AppState>,
    Extension(admitted): Extension<Admitted>,
    Path(id): Path<String>,
    body: Bytes,
) -> Result<Response, Failure> {
    let number = match number(&id) {
        Ok(number) => number,
        Err(refused) => return Ok(refused),
    };
    let amount = match amount(&body) {
        Ok(amount) => amount,
        Err(refused) => return Ok(refused),
    };
    // A spool Spoolman's clients can't see is not there for them to use.
    let (code, before) = match found(&state.pool, number).await? {
        Ok(found) => found,
        Err(not_found) => return Ok(not_found),
    };
    let report = Report {
        from: Reporter::Spoolman(admitted.entry),
        id: None,
        amount,
        print: None,
    };
    match client_usage::report(&state, &code, &report).await {
        Ok(()) => {}
        Err(Failure::Refused(text)) => return Ok(message(StatusCode::BAD_REQUEST, &text)),
        Err(Failure::Conflict(text)) => return Ok(message(StatusCode::CONFLICT, &text)),
        Err(failure) => return Err(failure),
    }
    // The use is taken off now. An answer that said otherwise would have it sent again and taken
    // off twice, so a spool that can't be read again is answered as it was before.
    let spool = match found(&state.pool, number).await {
        Ok(Ok((_, spool))) => spool,
        Ok(Err(_)) => before,
        Err(error) => {
            tracing::warn!(%error, "a spool could not be read again after a Spoolman use");
            before
        }
    };
    Ok(Json(spool).into_response())
}

/// The amount the body asks for, or Spoolman's answer to a body it would refuse.
fn amount(body: &[u8]) -> Result<Amount, Response> {
    let Json(form) = Json::<Value>::from_bytes(body).map_err(|_| {
        let input = String::from_utf8_lossy(body);
        invalid(
            json!(["body", 0]),
            "json_invalid",
            "JSON decode error",
            json!(input),
        )
    })?;
    let Value::Object(fields) = &form else {
        let said = "Input should be a valid dictionary or object to extract fields from";
        return Err(invalid(
            json!(["body"]),
            "model_attributes_type",
            said,
            form,
        ));
    };
    let weight = number_at(fields.get("use_weight"), "use_weight")?;
    let length = number_at(fields.get("use_length"), "use_length")?;
    match (weight, length) {
        (Some(grams), None) => Ok(Amount::Grams(grams)),
        (None, Some(millimeters)) => Ok(Amount::Millimeters(millimeters)),
        (Some(_), Some(_)) => Err(message(
            StatusCode::BAD_REQUEST,
            "Only specify either use_weight or use_length.",
        )),
        (None, None) => Err(message(
            StatusCode::BAD_REQUEST,
            "Either use_weight or use_length must be specified.",
        )),
    }
}

/// A number field as Spoolman reads one: absent or `null` is none, and a number may be sent as
/// text, as Spoolman's validation allows.
fn number_at(value: Option<&Value>, name: &str) -> Result<Option<f64>, Response> {
    let read = match value {
        None | Some(Value::Null) => return Ok(None),
        Some(Value::Number(number)) => number.as_f64(),
        Some(Value::String(text)) => text.trim().parse::<f64>().ok(),
        Some(_) => None,
    };
    read.filter(|number| number.is_finite())
        .map(Some)
        .ok_or_else(|| {
            let said = "Input should be a valid number";
            let input = value.cloned().unwrap_or(Value::Null);
            invalid(json!(["body", name]), "float_parsing", said, input)
        })
}

#[cfg(test)]
mod tests {
    use axum::body::to_bytes;

    use super::*;

    async fn refusal(body: &str) -> (u16, Value) {
        let response = amount(body.as_bytes()).expect_err("refused");
        let status = response.status().as_u16();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    #[test]
    fn a_weight_or_a_length_is_read_as_spoolman_reads_it() {
        let read = |body: &str| amount(body.as_bytes()).ok();
        assert_eq!(
            read(r#"{"use_length": 412.873}"#),
            Some(Amount::Millimeters(412.873))
        );
        assert_eq!(read(r#"{"use_weight": 5}"#), Some(Amount::Grams(5.0)));
        assert_eq!(
            read(r#"{"use_weight": "5.5", "use_length": null}"#),
            Some(Amount::Grams(5.5))
        );
    }

    #[tokio::test]
    async fn both_or_neither_is_refused_with_spoolman_s_message() {
        let (status, body) = refusal(r#"{"use_weight": 1, "use_length": 2}"#).await;
        assert_eq!(status, 400);
        assert_eq!(
            body["message"],
            "Only specify either use_weight or use_length."
        );
        let (status, body) = refusal("{}").await;
        assert_eq!(status, 400);
        assert_eq!(
            body["message"],
            "Either use_weight or use_length must be specified."
        );
    }

    #[tokio::test]
    async fn a_body_spoolman_could_not_read_is_invalid_where_it_is_wrong() {
        let (status, body) = refusal(r#"{"use_length": "far"}"#).await;
        assert_eq!(status, 422);
        assert_eq!(body["detail"][0]["loc"], json!(["body", "use_length"]));
        assert_eq!(body["detail"][0]["type"], "float_parsing");
        assert_eq!(body["detail"][0]["input"], "far");
        let (status, body) = refusal(r#"{"use_weight": true}"#).await;
        assert_eq!(status, 422);
        assert_eq!(body["detail"][0]["loc"], json!(["body", "use_weight"]));
        assert_eq!(body["detail"][0]["input"], true);
        let (_, body) = refusal("[1]").await;
        assert_eq!(body["detail"][0]["type"], "model_attributes_type");
        let (_, body) = refusal("{").await;
        assert_eq!(body["detail"][0]["type"], "json_invalid");
    }
}
