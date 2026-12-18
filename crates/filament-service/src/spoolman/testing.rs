//! What the Spoolman-compatible API's unit tests share: a body's fields, and what an answer said.

use axum::body::to_bytes;
use axum::response::Response;
use serde_json::Value;

use super::form::Fields;

/// `value`'s fields, as a body sends them.
pub fn fields(value: Value) -> Fields {
    match value {
        Value::Object(fields) => fields,
        other => panic!("not an object: {other}"),
    }
}

/// An answer's status and its JSON body.
pub async fn said(response: Response) -> (u16, Value) {
    let status = response.status().as_u16();
    let bytes = to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("a body");
    (status, serde_json::from_slice(&bytes).expect("JSON"))
}
