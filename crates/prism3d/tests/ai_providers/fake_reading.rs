//! Each provider reading a file, in its recorded request and answer shapes, so no test reaches a
//! live provider (ADR 0027). The model's name says how it answers: `blind` refuses images,
//! `broken` fails, `babble` answers prose, `empty` sees no purchase and `bare` no items; any other
//! finds one line. What it found names the seller as what it was sent: the image's media type, or
//! the text's first line.

use axum::Json;
use axum::Router;
use axum::extract::Path;
use axum::http::HeaderMap;
use axum::http::StatusCode;
use axum::http::header;
use axum::response::IntoResponse;
use axum::response::Response;
use axum::routing::post;
use serde_json::Value;
use serde_json::json;

use crate::KEY;

pub fn routes() -> Router {
    Router::new()
        .route("/v1/messages", post(anthropic))
        .route("/v1/responses", post(responses))
        .route("/v1beta/models/{call}", post(gemini))
        .route("/xai/v1/chat/completions", post(completions))
        .route("/v1/chat/completions", post(completions))
}

/// What a request carried for the model to read.
enum Sent {
    /// Text, as its first line.
    Text(String),
    /// A file, as its media type.
    File(String),
    Nothing,
}

impl Sent {
    /// What was sent, as the seller names it: `text:` and its first line, or a media type.
    fn seller(&self) -> String {
        match self {
            Self::Text(line) => format!("text:{line}"),
            Self::File(media_type) => media_type.clone(),
            Self::Nothing => "nothing".to_string(),
        }
    }
}

/// What the model found in `sent`, as text in the invoice schema.
fn found(model: &str, sent: &Sent) -> Result<String, Response> {
    let line = json!({ "name": "PolyTerra PLA", "detail": null, "sku": null, "quantity": 2,
        "total": 39.98, "gift": false, "filament": { "brand": "Polymaker",
        "product": "PolyTerra PLA", "color": "Charcoal Black", "code": null,
        "bought_as": "spool", "net_grams": 1000, "pack": null, "bundle": false } });
    let found = |purchase: bool, lines: Value| {
        json!({ "purchase": purchase, "seller": sent.seller(), "order_number": "PM-1",
                "order_date": "2026-12-01", "invoice_date": null, "currency": "USD",
                "lines": lines })
        .to_string()
    };
    match model {
        "blind" if !matches!(sent, Sent::Text(_)) => Err((
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": { "message": "This model does not support image input." } })),
        )
            .into_response()),
        "broken" => Err(StatusCode::INTERNAL_SERVER_ERROR.into_response()),
        "babble" => Ok("I could not find an invoice.".to_string()),
        "empty" => Ok(found(false, json!([]))),
        "bare" => Ok(found(true, json!([]))),
        _ => Ok(format!("```json\n{}\n```", found(true, json!([line])))),
    }
}

/// What a request was sent: its text if it has any, or else its file's media type.
fn sent(text: Option<&str>, media_type: Option<&str>) -> Sent {
    match (text, media_type) {
        (Some(text), _) => Sent::Text(text.lines().next().unwrap_or_default().to_string()),
        (None, Some(media_type)) => Sent::File(media_type.to_string()),
        (None, None) => Sent::Nothing,
    }
}

/// A data URL's media type.
fn media_type(url: &str) -> Option<&str> {
    url.strip_prefix("data:")?.split(';').next()
}

fn bearer(headers: &HeaderMap) -> bool {
    headers
        .get(header::AUTHORIZATION)
        .is_some_and(|value| value == format!("Bearer {KEY}").as_str())
}

async fn anthropic(headers: HeaderMap, Json(body): Json<Value>) -> Response {
    if headers.get("x-api-key").is_none_or(|key| key != KEY) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    assert_eq!(headers["anthropic-version"], "2026-10-21");
    let format = &body["output_config"]["format"];
    assert_eq!(format["type"], "json_schema");
    let schema = &format["schema"];
    assert_eq!(
        schema["properties"]["purchase"],
        json!({ "type": "boolean" })
    );
    assert!(
        schema["required"]
            .as_array()
            .expect("required invoice fields")
            .iter()
            .any(|field| field == "purchase")
    );
    assert!(
        body["system"]
            .as_str()
            .is_some_and(|text| !text.trim().is_empty())
    );
    let file = &body["messages"][0]["content"][0];
    let sent = sent(file["text"].as_str(), file["source"]["media_type"].as_str());
    match found(body["model"].as_str().unwrap_or_default(), &sent) {
        Ok(text) => Json(
            json!({ "type": "message", "role": "assistant", "stop_reason":
            "end_turn", "content": [{ "type": "text", "text": text }] }),
        )
        .into_response(),
        Err(failed) => failed,
    }
}

/// OpenAI's Responses, and a ChatGPT plan's, which must stream and not be stored.
async fn responses(headers: HeaderMap, Json(body): Json<Value>) -> Response {
    let chatgpt = body["stream"] == true;
    if !chatgpt && !bearer(&headers) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    assert_eq!(body["store"], false);
    assert_eq!(body["text"]["format"]["strict"], true);
    let file = &body["input"][0]["content"][0];
    let url = file["image_url"].as_str().or(file["file_data"].as_str());
    let sent = sent(file["text"].as_str(), url.and_then(media_type));
    let text = match found(body["model"].as_str().unwrap_or_default(), &sent) {
        Ok(text) => text,
        Err(failed) => return failed,
    };
    let response = json!({ "status": "completed", "output": [
        { "type": "reasoning", "summary": [] },
        { "type": "message", "content": [{ "type": "output_text", "text": text }] },
    ] });
    if !chatgpt {
        return Json(response).into_response();
    }
    let events = format!(
        "event: response.created\ndata: {{\"type\":\"response.created\"}}\n\n\
         event: response.completed\ndata: {}\n\n",
        json!({ "type": "response.completed", "response": response })
    );
    ([(header::CONTENT_TYPE, "text/event-stream")], events).into_response()
}

async fn gemini(Path(call): Path<String>, headers: HeaderMap, Json(body): Json<Value>) -> Response {
    if headers.get("x-goog-api-key").is_none_or(|key| key != KEY) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(model) = call.strip_suffix(":generateContent") else {
        return StatusCode::NOT_FOUND.into_response();
    };
    assert_eq!(
        body["generationConfig"]["responseMimeType"],
        "application/json"
    );
    let part = &body["contents"][0]["parts"][0];
    let sent = sent(
        part["text"].as_str(),
        part["inline_data"]["mime_type"].as_str(),
    );
    match found(model, &sent) {
        Ok(text) => Json(json!({ "candidates": [
            { "content": { "role": "model", "parts": [{ "text": text }] } },
        ] }))
        .into_response(),
        Err(failed) => failed,
    }
}

/// Chat completions, as xAI and every OpenAI-compatible server answer them.
async fn completions(headers: HeaderMap, Json(body): Json<Value>) -> Response {
    if headers.contains_key(header::AUTHORIZATION) && !bearer(&headers) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    assert_eq!(body["messages"][0]["role"], "system");
    assert_eq!(body["response_format"]["json_schema"]["strict"], true);
    let file = &body["messages"][1]["content"][0];
    let url = file["image_url"]["url"].as_str();
    let sent = sent(file["text"].as_str(), url.and_then(media_type));
    match found(body["model"].as_str().unwrap_or_default(), &sent) {
        Ok(text) => Json(json!({ "object": "chat.completion", "choices": [
            { "index": 0, "message": { "role": "assistant", "content": text } },
        ] }))
        .into_response(),
        Err(failed) => failed,
    }
}
