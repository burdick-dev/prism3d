//! Reading a Spoolman-compatible request body (ADR 0014), and answering in Spoolman's shapes: a
//! value Spoolman's validation would refuse answers 422 where it is wrong, and a refusal by the
//! public API's operations answers with a `message`.

use axum::Json;
use axum::http::StatusCode;
use axum::response::Response;
use rust_decimal::Decimal;
use serde_json::Map;
use serde_json::Value;
use serde_json::json;

use super::message;
use super::spools::invalid;
use crate::Failure;

/// A body's fields by name.
pub type Fields = Map<String, Value>;

/// The body as a JSON object, or Spoolman's answer to a body it could not read.
pub fn object(body: &[u8]) -> Result<Fields, Response> {
    let Json(form) = Json::<Value>::from_bytes(body).map_err(|_| {
        let input = String::from_utf8_lossy(body);
        invalid(
            json!(["body", 0]),
            "json_invalid",
            "JSON decode error",
            json!(input),
        )
    })?;
    match form {
        Value::Object(fields) => Ok(fields),
        other => {
            let said = "Input should be a valid dictionary or object to extract fields from";
            Err(invalid(
                json!(["body"]),
                "model_attributes_type",
                said,
                other,
            ))
        }
    }
}

/// A number field as Spoolman reads one: absent or `null` is none, and a number may be sent as
/// text, as Spoolman's validation allows.
pub fn number_at(value: Option<&Value>, name: &str) -> Result<Option<f64>, Response> {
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

/// A weight or a price, which Spoolman takes from 0 up, in grams or in money.
pub fn grams_at(fields: &Fields, name: &str) -> Result<Option<f64>, Response> {
    let value = fields.get(name);
    match number_at(value, name)? {
        Some(number) if number < 0.0 => Err(invalid(
            json!(["body", name]),
            "greater_than_equal",
            "Input should be greater than or equal to 0",
            value.cloned().unwrap_or(Value::Null),
        )),
        number => Ok(number),
    }
}

/// A text field: `None` when it is left out, `Some(None)` when it is `null` or blank, which
/// clears it, and the text, trimmed, otherwise. Longer than `limit` is refused, as Spoolman does.
pub fn text_at(
    fields: &Fields,
    name: &str,
    limit: usize,
) -> Result<Option<Option<String>>, Response> {
    let loc = json!(["body", name]);
    match fields.get(name) {
        None => Ok(None),
        Some(Value::Null) => Ok(Some(None)),
        Some(Value::String(text)) if text.chars().count() > limit => Err(invalid(
            loc,
            "string_too_long",
            &format!("String should have at most {limit} characters"),
            json!(text),
        )),
        Some(Value::String(text)) => {
            let text = text.trim();
            Ok(Some((!text.is_empty()).then(|| text.to_string())))
        }
        Some(other) => Err(invalid(
            loc,
            "string_type",
            "Input should be a valid string",
            other.clone(),
        )),
    }
}

/// A true-or-false field, as Spoolman reads one; absent or `null` is none.
pub fn flag_at(fields: &Fields, name: &str) -> Result<Option<bool>, Response> {
    match fields.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(flag)) => Ok(Some(*flag)),
        Some(Value::String(text)) if super::spools::flag(text).is_some() => {
            Ok(super::spools::flag(text))
        }
        Some(other) => Err(invalid(
            json!(["body", name]),
            "bool_parsing",
            "Input should be a valid boolean, unable to interpret input",
            other.clone(),
        )),
    }
}

/// A whole number Spoolman requires, such as `filament_id`.
pub fn required_number(fields: &Fields, name: &str) -> Result<i64, Response> {
    match fields.get(name) {
        None => Err(invalid(
            json!(["body", name]),
            "missing",
            "Field required",
            Value::Object(fields.clone()),
        )),
        Some(Value::Number(number)) if number.as_i64().is_some() => {
            Ok(number.as_i64().unwrap_or_default())
        }
        Some(Value::String(text)) if text.trim().parse::<i64>().is_ok() => {
            Ok(text.trim().parse().unwrap_or_default())
        }
        Some(other) => Err(invalid(
            json!(["body", name]),
            "int_parsing",
            "Input should be a valid integer",
            other.clone(),
        )),
    }
}

/// Grams as the public API keeps them, to the milligram.
pub fn decimal(grams: f64) -> Result<Decimal, Response> {
    Decimal::try_from(grams)
        .map(|grams| grams.round_dp(3))
        .map_err(|_| message(StatusCode::BAD_REQUEST, "The weight is too large."))
}

/// A key Prism3D does not take, sent with a value other than `same`, the one it would answer.
/// `null` is taken as left out, so a client that sends back every field it read is not refused.
pub fn refused_key(fields: &Fields, name: &str, same: &Value, why: &str) -> Result<(), Response> {
    match fields.get(name) {
        None | Some(Value::Null) => Ok(()),
        Some(sent) if sent == same || unchanged_extra(sent, same) => Ok(()),
        Some(_) => Err(message(StatusCode::BAD_REQUEST, why)),
    }
}

/// An `extra` that sends only values the spool already has, such as its own `code`.
fn unchanged_extra(sent: &Value, same: &Value) -> bool {
    match (sent, same) {
        (Value::Object(sent), Value::Object(same)) => sent
            .iter()
            .all(|(key, value)| value.is_null() || same.get(key) == Some(value)),
        _ => false,
    }
}

/// A refusal by one of the public API's operations, answered with its words as Spoolman answers:
/// a broken rule 400, a clash with what is stored 409, and something that is not there 404. Any
/// other failure stays one.
pub fn answered(failure: Failure) -> Result<Response, Failure> {
    let (status, text) = match failure {
        Failure::Refused(text) => (StatusCode::BAD_REQUEST, text),
        Failure::Conflict(text) => (StatusCode::CONFLICT, text),
        Failure::NotFound(text) => (StatusCode::NOT_FOUND, text),
        other => return Err(other),
    };
    Ok(message(status, &text))
}

#[cfg(test)]
mod tests {
    use axum::body::to_bytes;

    use super::*;

    async fn said(response: Response) -> (u16, Value) {
        let status = response.status().as_u16();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    fn fields(value: Value) -> Fields {
        match value {
            Value::Object(fields) => fields,
            _ => unreachable!(),
        }
    }

    #[tokio::test]
    async fn a_body_spoolman_could_not_read_is_invalid_where_it_is_wrong() {
        let (status, body) = said(object(b"{").unwrap_err()).await;
        assert_eq!(
            (status, body["detail"][0]["type"].clone()),
            (422, json!("json_invalid"))
        );
        let (_, body) = said(object(b"[1]").unwrap_err()).await;
        assert_eq!(body["detail"][0]["type"], "model_attributes_type");
        let sent = fields(json!({ "price": -1, "lot_nr": 7, "archived": "maybe" }));
        let (_, body) = said(grams_at(&sent, "price").unwrap_err()).await;
        assert_eq!(body["detail"][0]["loc"], json!(["body", "price"]));
        assert_eq!(body["detail"][0]["type"], "greater_than_equal");
        let (_, body) = said(text_at(&sent, "lot_nr", 64).unwrap_err()).await;
        assert_eq!(body["detail"][0]["type"], "string_type");
        let (_, body) = said(flag_at(&sent, "archived").unwrap_err()).await;
        assert_eq!(body["detail"][0]["type"], "bool_parsing");
        let (_, body) = said(required_number(&sent, "filament_id").unwrap_err()).await;
        assert_eq!(body["detail"][0]["type"], "missing");
        let long = fields(json!({ "lot_nr": "x".repeat(65) }));
        let (_, body) = said(text_at(&long, "lot_nr", 64).unwrap_err()).await;
        assert_eq!(body["detail"][0]["type"], "string_too_long");
    }

    #[test]
    fn values_read_as_spoolman_reads_them() {
        let sent = fields(json!({
            "price": "12.5", "lot_nr": "  ", "comment": " Opened ", "archived": "True",
            "filament_id": "12", "nothing": null,
        }));
        assert_eq!(grams_at(&sent, "price").ok(), Some(Some(12.5)));
        assert_eq!(grams_at(&sent, "nothing").ok(), Some(None));
        assert_eq!(text_at(&sent, "lot_nr", 64).ok(), Some(Some(None)));
        assert_eq!(
            text_at(&sent, "comment", 64).ok(),
            Some(Some(Some("Opened".to_string())))
        );
        assert_eq!(text_at(&sent, "absent", 64).ok(), Some(None));
        assert_eq!(flag_at(&sent, "archived").ok(), Some(Some(true)));
        assert_eq!(required_number(&sent, "filament_id").ok(), Some(12));
        assert_eq!(decimal(1.23456).ok(), Decimal::try_from(1.235).ok());
    }

    #[tokio::test]
    async fn a_refused_key_may_only_repeat_what_the_spool_has() {
        let same = json!({ "code": "\"K7Q2M\"" });
        let sent = fields(json!({
            "extra": { "code": "\"K7Q2M\"" }, "first_used": null, "filament_id": 12,
        }));
        assert!(refused_key(&sent, "extra", &same, "no").is_ok());
        assert!(refused_key(&sent, "first_used", &json!("2026-12-18T09:15:02Z"), "no").is_ok());
        assert!(refused_key(&sent, "filament_id", &json!(12), "no").is_ok());
        let (status, body) =
            said(refused_key(&sent, "filament_id", &json!(13), "Not here.").unwrap_err()).await;
        assert_eq!((status, body), (400, json!({ "message": "Not here." })));
        let other = fields(json!({ "extra": { "colour": "\"red\"" } }));
        assert!(refused_key(&other, "extra", &same, "no").is_err());
    }

    #[tokio::test]
    async fn a_refusal_answers_with_its_words_and_its_status() {
        for (failure, status) in [
            (Failure::Refused("Rule.".into()), 400),
            (Failure::Conflict("Clash.".into()), 409),
            (Failure::NotFound("Gone.".into()), 404),
        ] {
            let (said_status, body) = said(answered(failure).unwrap()).await;
            assert_eq!(said_status, status);
            assert!(body["message"].is_string());
        }
        assert!(answered(Failure::Database(sqlx::Error::RowNotFound)).is_err());
    }
}
