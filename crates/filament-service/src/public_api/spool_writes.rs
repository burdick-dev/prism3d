//! Adding and editing a spool through the public API (ADR 0021). Each calls the same change the
//! app's routes do and answers the spool as the contract gives it.

use std::collections::HashMap;

use axum::Json;
use axum::extract::Path;
use axum::extract::Query;
use axum::extract::State;
use axum::extract::rejection::JsonRejection;
use axum::http::HeaderMap;
use axum::http::HeaderValue;
use axum::http::StatusCode;
use axum::http::header::IF_MATCH;
use axum::http::header::LOCATION;
use axum::response::Response;
use filament::spool_code::SpoolCode;
use serde_json::Value;

use super::Params;
use super::caller::Caller;
use super::problem::Problem;
use super::spool_actions::body;
use super::spool_actions::place_of;
use super::spool_patch::patched;
use super::spool_request::Reading;
use super::spool_request::new_spool;
use super::spools::answered;
use super::spools::read_one;
use super::spools::version;
use crate::AppState;
use crate::Failure;
use crate::details_edit;
use crate::edit;
use crate::history;
use crate::spools;

const SPOOLS: &str = "spools:write";

/// Adds one spool and answers it with 201 and its address.
pub async fn add(
    caller: Caller,
    State(state): State<AppState>,
    Query(params): Query<HashMap<String, String>>,
    form: Result<Json<Value>, JsonRejection>,
) -> Result<Response, Problem> {
    caller.needs(SPOOLS)?;
    let units = Params(params).only_units()?;
    let form = body(form)?;
    let mut reading = Reading::default();
    let spool = new_spool(&form, &mut reading);
    let place = form
        .get("place")
        .filter(|place| !place.is_null())
        .map(|place| place_of(place, &mut reading.errors));
    let Some(spool) = spool.filter(|_| reading.errors.is_empty()) else {
        return Err(Problem::invalid(reading.errors));
    };
    let added = spools::add_spools(&state, spool, place.as_ref()).await?;
    let code = added
        .first()
        .map(|added| added.code.clone())
        .ok_or(Failure::Refused("No spool was added.".to_string()))?;
    let mut response = answered(&state, &code, units).await?;
    *response.status_mut() = StatusCode::CREATED;
    let location = HeaderValue::from_str(&format!("/api/filament/v1/spools/{code}"));
    response
        .headers_mut()
        .extend(location.into_iter().map(|location| (LOCATION, location)));
    Ok(response)
}

/// Whether the spool at `version` may be edited: with no `If-Match`, or one naming that version
/// or `*`.
pub(super) fn matches(headers: &HeaderMap, version: &str) -> bool {
    headers.get(IF_MATCH).is_none_or(|expected| {
        expected.to_str().is_ok_and(|expected| {
            expected
                .split(',')
                .any(|tag| tag.trim() == version || tag.trim() == "*")
        })
    })
}

/// Edits a spool by a JSON Merge Patch, in one change. With `If-Match`, a spool changed since
/// that version answers 412 and is not edited.
pub async fn edit(
    caller: Caller,
    State(state): State<AppState>,
    Path(code): Path<SpoolCode>,
    Query(params): Query<HashMap<String, String>>,
    headers: HeaderMap,
    form: Result<Json<Value>, JsonRejection>,
) -> Result<Response, Problem> {
    caller.needs(SPOOLS)?;
    let units = Params(params).only_units()?;
    let patch = body(form)?;
    let mut change = state.pool.begin().await?;
    // Held until the edit is stored, so the version checked is the one edited.
    history::current(&mut change, &code).await?;
    let read = read_one(&state, &code).await?;
    if !matches(&headers, &version(&read)) {
        return Err(Problem::changed());
    }
    let now = edit::stored(&mut change, &code).await?;
    let mut reading = Reading::default();
    let shown = read.row.details.0.shown();
    let (form, edits) = patched(&patch, now, shown.as_ref(), &mut reading);
    if !reading.errors.is_empty() {
        return Err(Problem::invalid(reading.errors));
    }
    if !edits.is_empty() {
        details_edit::apply(&mut change, &code, &edits).await?;
    }
    edit::apply(&mut change, &code, form).await?;
    change.commit().await?;
    answered(&state, &code, units).await
}

#[cfg(test)]
mod tests {
    use axum::http::HeaderMap;
    use axum::http::HeaderValue;
    use axum::http::header::IF_MATCH;

    use super::matches;

    fn asking(tags: &[u8]) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(IF_MATCH, HeaderValue::from_bytes(tags).unwrap());
        headers
    }

    #[test]
    fn an_edit_goes_ahead_without_if_match_or_with_one_naming_this_version() {
        assert!(matches(&HeaderMap::new(), "\"v1\""));
        assert!(matches(&asking(b"\"v0\", \"v1\""), "\"v1\""));
        assert!(matches(&asking(b"*"), "\"v1\""));
        assert!(!matches(&asking(b"\"v0\""), "\"v1\""));
        assert!(!matches(&asking(b"\xff"), "\"v1\""));
    }
}
