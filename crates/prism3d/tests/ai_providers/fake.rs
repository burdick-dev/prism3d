//! A provider answering as Anthropic, OpenAI, Gemini or an OpenAI-compatible server does, in their
//! recorded shapes, so no test reaches a live provider (ADR 0027). It takes only `KEY`.

use std::time::Duration;

use axum::Json;
use axum::Router;
use axum::http::HeaderMap;
use axum::http::StatusCode;
use axum::http::header;
use axum::response::IntoResponse;
use axum::response::Response;
use axum::routing::get;
use serde_json::json;

use crate::KEY;
use crate::common;

/// Serves the fake; answers its `host:port`.
pub async fn provider() -> String {
    let router = Router::new()
        .route("/v1/models", get(models))
        .route("/v1beta/models", get(gemini))
        .route("/keyed/models", get(keyed))
        .route("/pause/models", get(pause))
        .route("/loop/models", get(again))
        .route("/slow/models", get(slow))
        .route("/big/models", get(big))
        .route("/away/models", get(away))
        .route("/same/models", get(same))
        .route("/text/models", get(|| async { "not a list" }))
        .route(
            "/broken/models",
            get(|| async { StatusCode::INTERNAL_SERVER_ERROR }),
        );
    common::serve_fake(router).await
}

/// The key a request carried, in any provider's way of sending one.
fn key(headers: &HeaderMap) -> Option<String> {
    let header = |name: &str| headers.get(name)?.to_str().ok().map(str::to_string);
    header("x-api-key")
        .or_else(|| header("x-goog-api-key"))
        .or_else(|| {
            header("authorization")?
                .strip_prefix("Bearer ")
                .map(str::to_string)
        })
}

fn refused(headers: &HeaderMap) -> bool {
    key(headers).is_some_and(|key| key != KEY)
}

async fn models(headers: HeaderMap) -> Response {
    if refused(&headers) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    if headers.contains_key("x-api-key") {
        assert_eq!(headers["anthropic-version"], "2026-10-21");
        return Json(json!({ "data": [
            { "type": "model", "id": "claude-sonnet-5-5", "display_name": "Claude Sonnet 5.5",
              "capabilities": { "image_input": { "supported": true },
                                "structured_outputs": { "supported": true } } },
            { "type": "model", "id": "claude-text", "display_name": "Claude Text",
              "capabilities": { "image_input": { "supported": false } } },
        ], "has_more": false, "first_id": "claude-sonnet-5-5", "last_id": "claude-text" }))
        .into_response();
    }
    Json(json!({ "object": "list", "data": [
        { "id": "gpt-5", "object": "model", "owned_by": "openai" },
        { "id": "qwen3-vl", "object": "model", "owned_by": "library" },
    ] }))
    .into_response()
}

/// An OpenAI-compatible server that needs a key.
async fn keyed(headers: HeaderMap) -> Response {
    if key(&headers).is_none() {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    models(headers).await
}

/// Answers after a pause, long enough for a test to change the saved provider meanwhile.
async fn pause(headers: HeaderMap) -> Response {
    tokio::time::sleep(Duration::from_millis(400)).await;
    models(headers).await
}

/// Sends the request back to itself, again and again.
async fn again() -> Response {
    (StatusCode::FOUND, [(header::LOCATION, "/loop/models")]).into_response()
}

async fn gemini(headers: HeaderMap) -> Response {
    if refused(&headers) || key(&headers).is_none() {
        return StatusCode::FORBIDDEN.into_response();
    }
    Json(json!({ "models": [
        { "name": "models/gemini-3-pro", "displayName": "Gemini 3 Pro",
          "supportedGenerationMethods": ["generateContent", "countTokens"] },
        { "name": "models/text-embedding-005", "displayName": "Text Embedding",
          "supportedGenerationMethods": ["embedContent"] },
    ] }))
    .into_response()
}

async fn slow() -> Response {
    tokio::time::sleep(Duration::from_secs(5)).await;
    Json(json!({ "data": [] })).into_response()
}

async fn big() -> Response {
    let name = "m".repeat(200);
    let data: Vec<_> = (0..1000)
        .map(|at| json!({ "id": format!("{name}{at}") }))
        .collect();
    Json(json!({ "data": data })).into_response()
}

/// Sends the request to the same server under another name: another host.
async fn away(headers: HeaderMap) -> Response {
    let host = headers[header::HOST].to_str().expect("host");
    let elsewhere = format!(
        "http://{}/v1/models",
        host.replace("127.0.0.1", "localhost")
    );
    (StatusCode::FOUND, [(header::LOCATION, elsewhere)]).into_response()
}

async fn same() -> Response {
    (
        StatusCode::TEMPORARY_REDIRECT,
        [(header::LOCATION, "/v1/models")],
    )
        .into_response()
}
