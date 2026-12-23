//! Asking each provider to read a file, in its own documented request, for an answer in the
//! invoice schema: Anthropic's Messages, OpenAI's Responses (streamed, unstored, for a ChatGPT
//! plan), Gemini's `generateContent`, and chat completions for xAI and OpenAI-compatible servers.
//! Chat completions take no PDF, so a PDF is not sent to them.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use filament::invoice::ai::Content;
use filament::invoice::ai::INSTRUCTIONS;
use filament::invoice::ai::schema;
use serde_json::Value;
use serde_json::json;
use url::Url;

use crate::ai::provider::Kind;
use crate::ai::reach::Endpoints;
use crate::ai::reach::Failure;

/// The most tokens Anthropic may answer with: an invoice's lines, with room to think first.
const MOST_TOKENS: u32 = 32_000;

/// What the person's message says beside the file.
const ASKING: &str = "Read the purchase in this file.";

/// Where a read is sent: the URL, and whether it may be at any address.
pub fn url(
    endpoints: &Endpoints,
    kind: Kind,
    address: Option<(&str, bool)>,
    model: &str,
) -> Result<(String, bool), Failure> {
    match kind {
        Kind::Anthropic => Ok((format!("{}/messages", endpoints.anthropic), true)),
        Kind::Openai | Kind::Chatgpt => Ok((format!("{}/responses", endpoints.openai), true)),
        Kind::Gemini => Ok((gemini_url(&endpoints.gemini, model)?, true)),
        Kind::Xai | Kind::OpenaiCompatible => completions_url(endpoints, kind, address),
    }
}

/// xAI's chat completions, or an OpenAI-compatible server's at its address.
fn completions_url(
    endpoints: &Endpoints,
    kind: Kind,
    address: Option<(&str, bool)>,
) -> Result<(String, bool), Failure> {
    if kind.native() {
        return Ok((format!("{}/chat/completions", endpoints.xai), true));
    }
    let (address, confirmed) = address.ok_or(Failure::Unreachable)?;
    Ok((format!("{address}/chat/completions"), confirmed))
}

/// `{base}/models/{model}:generateContent`, the model's id kept to one path segment.
fn gemini_url(base: &str, model: &str) -> Result<String, Failure> {
    let mut url = Url::parse(base).map_err(|_not_an_address| Failure::Unreachable)?;
    url.path_segments_mut()
        .map_err(|()| Failure::Unreachable)?
        .push("models")
        .push(&format!("{model}:generateContent"));
    Ok(url.into())
}

/// The request asking `model` to read `content`.
pub fn body(kind: Kind, model: &str, content: &Content) -> Result<Value, Failure> {
    Ok(match kind {
        Kind::Anthropic => anthropic(model, content),
        Kind::Openai | Kind::Chatgpt => responses(model, content, kind.signs_in()),
        Kind::Gemini => gemini(content),
        Kind::Xai | Kind::OpenaiCompatible => completions(model, content)?,
    })
}

fn encoded(data: &[u8]) -> String {
    STANDARD.encode(data)
}

fn data_url(media_type: &str, data: &[u8]) -> String {
    format!("data:{media_type};base64,{}", encoded(data))
}

fn anthropic(model: &str, content: &Content) -> Value {
    let file = match content {
        Content::Text(text) => json!({ "type": "text", "text": text }),
        Content::Image { media_type, data } => json!({ "type": "image", "source":
            { "type": "base64", "media_type": media_type, "data": encoded(data) } }),
        Content::Pdf(data) => json!({ "type": "document", "source":
            { "type": "base64", "media_type": "application/pdf", "data": encoded(data) } }),
    };
    json!({
        "model": model,
        "max_tokens": MOST_TOKENS,
        "system": INSTRUCTIONS,
        "messages": [{ "role": "user", "content": [file, { "type": "text", "text": ASKING }] }],
        "output_config": { "format": { "type": "json_schema", "schema": schema() } },
    })
}

/// OpenAI's Responses; a ChatGPT plan's must be streamed.
fn responses(model: &str, content: &Content, streamed: bool) -> Value {
    let file = match content {
        Content::Text(text) => json!({ "type": "input_text", "text": text }),
        Content::Image { media_type, data } => {
            json!({ "type": "input_image", "image_url": data_url(media_type, data) })
        }
        Content::Pdf(data) => json!({ "type": "input_file", "filename": "invoice.pdf",
            "file_data": data_url("application/pdf", data) }),
    };
    json!({
        "model": model,
        "instructions": INSTRUCTIONS,
        "input": [{ "role": "user", "content": [file, { "type": "input_text", "text": ASKING }] }],
        "text": { "format": { "type": "json_schema", "name": "invoice", "strict": true,
                              "schema": schema() } },
        "store": false,
        "stream": streamed,
    })
}

fn gemini(content: &Content) -> Value {
    let inline = |media_type: &str, data: &[u8]| json!({ "inline_data": { "mime_type": media_type, "data": encoded(data) } });
    let file = match content {
        Content::Text(text) => json!({ "text": text }),
        Content::Image { media_type, data } => inline(media_type, data),
        Content::Pdf(data) => inline("application/pdf", data),
    };
    json!({
        "systemInstruction": { "parts": [{ "text": INSTRUCTIONS }] },
        "contents": [{ "role": "user", "parts": [file, { "text": ASKING }] }],
        "generationConfig": { "responseMimeType": "application/json",
                              "responseJsonSchema": schema() },
    })
}

fn completions(model: &str, content: &Content) -> Result<Value, Failure> {
    let file = match content {
        Content::Text(text) => json!({ "type": "text", "text": text }),
        Content::Image { media_type, data } => {
            json!({ "type": "image_url", "image_url": { "url": data_url(media_type, data) } })
        }
        Content::Pdf(_) => return Err(Failure::FileRefused),
    };
    Ok(json!({
        "model": model,
        "messages": [
            { "role": "system", "content": INSTRUCTIONS },
            { "role": "user", "content": [file, { "type": "text", "text": ASKING }] },
        ],
        "response_format": { "type": "json_schema", "json_schema":
            { "name": "invoice", "strict": true, "schema": schema() } },
    }))
}

/// The text a successful answer gives, if it finished: Anthropic's text blocks, the Responses'
/// output text, Gemini's first candidate's parts, or the first chat completion's message.
pub fn text(kind: Kind, answer: &Value) -> Option<String> {
    let parts = match kind {
        Kind::Anthropic => anthropic_text(answer),
        Kind::Openai | Kind::Chatgpt => responses_text(answer),
        Kind::Gemini => gemini_text(answer),
        Kind::Xai | Kind::OpenaiCompatible => {
            vec![answer.pointer("/choices/0/message/content")?.as_str()?]
        }
    };
    (!parts.is_empty()).then(|| parts.concat())
}

/// Anthropic's text blocks, none when it refused.
fn anthropic_text(answer: &Value) -> Vec<&str> {
    match answer.get("stop_reason").and_then(Value::as_str) {
        Some("refusal") | None => Vec::new(),
        Some(_) => typed(&answer["content"], "text", "text"),
    }
}

fn responses_text(answer: &Value) -> Vec<&str> {
    let output = answer.get("output").and_then(Value::as_array);
    output
        .into_iter()
        .flatten()
        .filter_map(|item| item.get("content"))
        .flat_map(|content| typed(content, "output_text", "text"))
        .collect()
}

fn gemini_text(answer: &Value) -> Vec<&str> {
    let parts = answer
        .pointer("/candidates/0/content/parts")
        .and_then(Value::as_array);
    parts
        .into_iter()
        .flatten()
        .filter_map(|part| part.get("text")?.as_str())
        .collect()
}

/// The `field` of each entry of `list` whose `type` is `kind`.
fn typed<'a>(list: &'a Value, kind: &str, field: &str) -> Vec<&'a str> {
    list.as_array()
        .into_iter()
        .flatten()
        .filter(|entry| entry.get("type").and_then(Value::as_str) == Some(kind))
        .filter_map(|entry| entry.get(field)?.as_str())
        .collect()
}

#[cfg(test)]
#[path = "asks_tests.rs"]
mod tests;
