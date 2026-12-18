//! The public filament API at `/api/filament/v1` (ADR 0021): a versioned contract for integrations,
//! described by `api/v1.yaml`, beside the app's own API, which may change with its screens. Each
//! operation calls the same code the app's routes do; only the shape, the units and who may call
//! differ. The proxy forwards it only while sign-in is required.

mod caller;
mod catalog;
pub(crate) use catalog::hex_list;
mod condition;
mod drying_request;
mod drying_runs;
mod labels;
mod page;
pub(crate) mod places;
mod problem;
mod spool_actions;
mod spool_lifecycle;
mod spool_patch;
pub(crate) mod spool_reads;
mod spool_request;
mod spool_writes;
mod spools;
mod units;

use std::collections::HashMap;

use axum::Json;
use axum::Router;
use axum::http::HeaderValue;
use axum::http::header::ETAG;
use axum::response::IntoResponse;
use axum::response::Response;
use axum::routing::any;
use axum::routing::delete;
use axum::routing::get;
use axum::routing::post;
use serde_json::Value;
use sha2::Digest;
use sha2::Sha256;

use crate::AppState;
use page::Page;
use problem::FieldError;
use problem::Problem;
use units::Units;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/api/filament/v1/catalog/filaments",
            get(catalog::search).fallback(no_such_operation),
        )
        .route(
            "/api/filament/v1/catalog/filaments/{filament_id}",
            get(catalog::filament).fallback(no_such_operation),
        )
        .route(
            "/api/filament/v1/catalog/colors/{color_id}",
            get(catalog::color).fallback(no_such_operation),
        )
        .route(
            "/api/filament/v1/drying",
            get(drying_runs::list)
                .post(drying_runs::record)
                .fallback(no_such_operation),
        )
        .route(
            "/api/filament/v1/drying/{run_id}",
            get(drying_runs::one)
                .patch(drying_runs::correct)
                .fallback(no_such_operation),
        )
        .route(
            "/api/filament/v1/labels/spools/{code}",
            get(labels::spool).fallback(no_such_operation),
        )
        .route(
            "/api/filament/v1/labels/colors/{color_id}",
            get(labels::color).fallback(no_such_operation),
        )
        .route(
            "/api/filament/v1/labels/places/{place_code}",
            get(labels::place).fallback(no_such_operation),
        )
        .route(
            "/api/filament/v1/places",
            get(places::list).fallback(no_such_operation),
        )
        .route(
            "/api/filament/v1/places/{place_code}",
            get(places::one).fallback(no_such_operation),
        )
        .merge(spool_routes())
        .route("/api/filament/v1/{*rest}", any(no_such_operation))
}

/// A spool's operations: reading and changing it, its actions, and what is observed about it.
fn spool_routes() -> Router<AppState> {
    Router::new()
        .route(
            "/api/filament/v1/spools",
            get(spools::list)
                .post(spool_writes::add)
                .fallback(no_such_operation),
        )
        .route(
            "/api/filament/v1/spools/{code}",
            get(spools::one)
                .patch(spool_writes::edit)
                .delete(spool_lifecycle::delete)
                .fallback(no_such_operation),
        )
        .route(
            "/api/filament/v1/spools/{code}/used-up",
            post(spool_actions::used_up).fallback(no_such_operation),
        )
        .route(
            "/api/filament/v1/spools/{code}/in-stock",
            post(spool_actions::in_stock).fallback(no_such_operation),
        )
        .route(
            "/api/filament/v1/spools/{code}/removed",
            post(spool_lifecycle::remove).fallback(no_such_operation),
        )
        .route(
            "/api/filament/v1/spools/{code}/restored",
            post(spool_lifecycle::restore).fallback(no_such_operation),
        )
        .route(
            "/api/filament/v1/spools/{code}/tags",
            post(spool_actions::add_tag).fallback(no_such_operation),
        )
        .route(
            "/api/filament/v1/spools/{code}/tags/{tag_id}",
            delete(spool_actions::remove_tag).fallback(no_such_operation),
        )
        .route(
            "/api/filament/v1/spools/{code}/move",
            post(spool_actions::move_spool).fallback(no_such_operation),
        )
        .route(
            "/api/filament/v1/spools/{code}/return",
            post(spool_actions::return_spool).fallback(no_such_operation),
        )
        .route(
            "/api/filament/v1/spools/{code}/usage",
            post(condition::report_usage).fallback(no_such_operation),
        )
        .route(
            "/api/filament/v1/spools/{code}/weighings",
            post(condition::weigh).fallback(no_such_operation),
        )
}

/// Any other address under the public API, or a method its operation does not take, so a client
/// is told in the API's own format rather than with a bare 405.
async fn no_such_operation() -> Problem {
    Problem::not_found("The public API has no operation at this address with this method.")
}

/// `body` with an `ETag` of `version`: the resource in the default units, so a client that asks
/// for other units sees the same version.
fn tagged(version: &Value, body: Value) -> Response {
    let mut response = Json(body).into_response();
    let etag = HeaderValue::from_str(&etag(version));
    response
        .headers_mut()
        .extend(etag.into_iter().map(|etag| (ETAG, etag)));
    response
}

/// The `ETag` of `version`, quoted.
fn etag(version: &Value) -> String {
    let digest = Sha256::digest(version.to_string().as_bytes());
    let hex: String = digest[..8]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    format!("\"{hex}\"")
}

/// A request's query parameters, read so that every wrong one is named in a single 422.
struct Params(HashMap<String, String>);

impl Params {
    fn get(&self, name: &str) -> Option<&str> {
        self.0.get(name).map(String::as_str)
    }

    fn units(&self, errors: &mut Vec<FieldError>) -> Units {
        Units::parse(self.get("units")).unwrap_or_else(|error| {
            errors.push(error);
            Units::default()
        })
    }

    fn page(&self, errors: &mut Vec<FieldError>) -> Page {
        Page::parse(self.get("limit"), self.get("cursor")).unwrap_or_else(|wrong| {
            errors.extend(wrong);
            Page {
                offset: 0,
                limit: 0,
            }
        })
    }

    /// A `true` or `false` parameter; left out is `false`.
    fn flag(&self, name: &str, errors: &mut Vec<FieldError>) -> bool {
        match self.get(name) {
            None | Some("false") => false,
            Some("true") => true,
            Some(_) => {
                errors.push(FieldError::parameter(name, "Send true or false."));
                false
            }
        }
    }

    /// The units, for an operation whose only parameter is `units`.
    fn only_units(&self) -> Result<Units, Problem> {
        Units::parse(self.get("units")).map_err(|error| Problem::invalid(vec![error]))
    }
}
