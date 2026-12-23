//! Translate bad retained data into the shared replay error without exposing payloads.

use std::fmt::Display;

use prism3d_contracts::machines::usage_v1::{PAGE_LIMIT, ReadError};
use serde::de::DeserializeOwned;
use serde_json::Value;

pub(super) fn invalid<E: Display>(field: &'static str) -> impl FnOnce(E) -> ReadError {
    move |error| {
        tracing::warn!(field, %error, "invalid Machines replay field");
        ReadError::InvalidHistory
    }
}

pub(super) fn decode<T: DeserializeOwned>(
    record: &'static str,
    value: Value,
) -> Result<T, ReadError> {
    serde_json::from_value(value).map_err(|error| {
        // Serde's message can contain a value from the retained payload.
        tracing::warn!(record, category = ?error.classify(), "invalid Machines replay payload");
        ReadError::InvalidHistory
    })
}

pub(super) fn sql_page_limit() -> i64 {
    i64::try_from(PAGE_LIMIT).expect("the v1 replay page limit fits a Postgres bigint")
}
