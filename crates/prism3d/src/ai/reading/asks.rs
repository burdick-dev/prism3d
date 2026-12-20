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
    let native = |base: &str, path: &str| Ok((format!("{base}{path}"), true));
    match kind {
        Kind::Anthropic => native(&endpoints.anthropic, "/messages"),
        Kind::Openai | Kind::Chatgpt => native(&endpoints.openai, "/responses"),
        Kind::Xai => native(&endpoints.xai, "/chat/completions"),
        Kind::Gemini => Ok((gemini_url(&endpoints.gemini, model)?, true)),
        Kind::OpenaiCompatible => {
            let (address, confirmed) = address.ok_or(Failure::Unreachable)?;
            Ok((format!("{address}/chat/completions"), confirmed))
        }
    }
}

/// `{base}/models/{model}:generateContent`, the model's id kept to one path segment.
fn gemini_url(base: &str, model: &str) -> Result<String, Failure> {
    let mut url = Url::parse(base).map_err(|_| Failure::Unreachable)?;
    url.path_segments_mut()
        .map_err(|_| Failure::Unreachable)?
        .push("models")
        .push(&format!("{model}:generateContent"));
    Ok(url.into())
}

/// The request asking `model` to read `content`.
pub fn body(kind: Kind, model: &str, content: &Content) -> Result<Value, Failure> {
    Ok(match kind {
        Kind::Anthropic => anthropic(model, content),
        Kind::Openai => responses(model, content),
        Kind::Chatgpt => {
            let mut body = responses(model, content);
            body["stream"] = json!(true);
            body
        }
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

fn responses(model: &str, content: &Content) -> Value {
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
    let joined = |parts: Vec<&str>| (!parts.is_empty()).then(|| parts.concat());
    match kind {
        Kind::Anthropic => {
            (answer.get("stop_reason")? != "refusal").then_some(())?;
            joined(typed(answer.get("content")?, "text", "text"))
        }
        Kind::Openai | Kind::Chatgpt => {
            let output = answer.get("output")?.as_array()?;
            let parts = output
                .iter()
                .filter_map(|item| item.get("content"))
                .flat_map(|content| typed(content, "output_text", "text"))
                .collect();
            joined(parts)
        }
        Kind::Gemini => {
            let parts = answer.pointer("/candidates/0/content/parts")?.as_array()?;
            joined(
                parts
                    .iter()
                    .filter_map(|part| part.get("text")?.as_str())
                    .collect(),
            )
        }
        Kind::Xai | Kind::OpenaiCompatible => {
            let content = answer.pointer("/choices/0/message/content")?.as_str()?;
            Some(content.to_string())
        }
    }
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
