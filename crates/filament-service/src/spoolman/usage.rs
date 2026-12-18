//! Taking filament off a spool through the Spoolman-compatible API (ADR 0014): `PUT
//! /spool/{spool_id}/use`, as Moonraker and OctoPrint-Spoolman send it. It is the public API's
//! usage report with no print and no report id, recorded against the allowlist entry that sent it.
//! Nothing in the request lets a repeat be recognized, so a `use` sent again is taken off again.
//! `PUT /spool/{spool_id}/measure` is the public API's weighing, from the spool's gross weight.

use axum::Extension;
use axum::Json;
use axum::body::Bytes;
use axum::extract::Path;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::response::Response;

use super::Admitted;
use super::form::answered;
use super::form::decimal;
use super::form::number_at;
use super::form::object;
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
use crate::finishing;
use filament::spool_change::Weighing;
use serde_json::Value;
use serde_json::json;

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

/// Weighs the spool from its gross weight on a scale, through the public API's weighing, which
/// takes the empty spool's weight off, and answers the spool.
pub async fn measure(
    State(state): State<AppState>,
    Path(id): Path<String>,
    body: Bytes,
) -> Result<Response, Failure> {
    let number = match number(&id) {
        Ok(number) => number,
        Err(refused) => return Ok(refused),
    };
    let scale = match gross(&body) {
        Ok(scale) => scale,
        Err(refused) => return Ok(refused),
    };
    let code = match found(&state.pool, number).await? {
        Ok((code, _)) => code,
        Err(not_found) => return Ok(not_found),
    };
    let weighing = Weighing {
        scale_grams: Some(scale),
        remaining_grams: None,
    };
    if let Err(failure) = finishing::weigh_spool(&state, &code, &weighing, false).await {
        return answered(failure);
    }
    shown(&state, number).await
}

/// The spool as it is now, or the 404 that says why it is not shown.
pub async fn shown(state: &AppState, number: i64) -> Result<Response, Failure> {
    Ok(match found(&state.pool, number).await? {
        Ok((_, spool)) => Json(spool).into_response(),
        Err(not_found) => not_found,
    })
}

/// The gross weight a `measure` sends, which Spoolman requires.
fn gross(body: &[u8]) -> Result<rust_decimal::Decimal, Response> {
    let fields = object(body)?;
    if !fields.contains_key("weight") {
        let detail = Value::Object(fields.clone());
        return Err(invalid(
            json!(["body", "weight"]),
            "missing",
            "Field required",
            detail,
        ));
    }
    match number_at(fields.get("weight"), "weight")? {
        Some(grams) if grams >= 0.0 => decimal(grams),
        _ => Err(message(
            StatusCode::BAD_REQUEST,
            "Send the spool's weight on the scale, in grams.",
        )),
    }
}

/// The amount the body asks for, or Spoolman's answer to a body it would refuse.
fn amount(body: &[u8]) -> Result<Amount, Response> {
    let fields = object(body)?;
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
