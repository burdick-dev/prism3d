//! The models a provider offers, read from its own list, which is also how a provider is checked
//! before it is saved: a list answered means the address, and any key, work.

use reqwest::header::HeaderMap;
use reqwest::header::HeaderName;
use reqwest::header::HeaderValue;
use serde::Serialize;
use serde_json::Value;

use super::provider::Kind;
use super::reach::Destination;
use super::reach::Endpoints;
use super::reach::Failure;
use super::reach::Reach;

/// The Anthropic API version every request names.
const ANTHROPIC_VERSION: &str = "2026-10-21";

/// The most models kept from one list.
const MOST_MODELS: usize = 2000;

/// A model as Settings offers it. Only Anthropic says whether a model reads images; elsewhere it is
/// not reported.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Model {
    pub id: String,
    pub name: String,
    pub reads_images: Option<bool>,
}

/// Where a list is asked for: a native provider, or an OpenAI-compatible address.
pub struct Asking<'a> {
    pub kind: Kind,
    /// The OpenAI-compatible address, and whether the person confirmed it on their network.
    pub address: Option<(&'a str, bool)>,
    pub key: Option<&'a str>,
}

/// The provider's models, in its own order.
pub async fn list(reach: &Reach, asking: &Asking<'_>) -> Result<Vec<Model>, Failure> {
    let (url, any_address) = list_url(reach, asking)?;
    let headers = headers(asking.kind, asking.key)?;
    let to = Destination {
        url: &url,
        any_address,
    };
    let answer = reach.get_json(&to, headers).await?;
    let models = match asking.kind {
        Kind::Anthropic => anthropic(&answer),
        Kind::Gemini => gemini(&answer),
        Kind::Openai | Kind::OpenaiCompatible => openai(&answer),
    };
    models.ok_or(Failure::Answer)
}

fn list_url(reach: &Reach, asking: &Asking<'_>) -> Result<(String, bool), Failure> {
    if asking.kind.native() {
        return Ok((native_list(&reach.endpoints, asking.kind), true));
    }
    let (address, confirmed) = asking.address.ok_or(Failure::Unreachable)?;
    Ok((format!("{address}/models"), confirmed))
}

fn native_list(endpoints: &Endpoints, kind: Kind) -> String {
    match kind {
        Kind::Anthropic => format!("{}/models?limit=1000", endpoints.anthropic),
        Kind::Gemini => format!("{}/models?pageSize=1000", endpoints.gemini),
        Kind::Openai | Kind::OpenaiCompatible => format!("{}/models", endpoints.openai),
    }
}

/// Each provider's way of sending a key, each marked sensitive so it is never logged.
fn headers(kind: Kind, key: Option<&str>) -> Result<HeaderMap, Failure> {
    let mut headers = HeaderMap::new();
    for (name, value) in key.map(|key| key_headers(kind, key)).unwrap_or_default() {
        let mut value = HeaderValue::from_str(&value).map_err(|_| Failure::Key)?;
        value.set_sensitive(name != "anthropic-version");
        headers.insert(HeaderName::from_static(name), value);
    }
    Ok(headers)
}

fn key_headers(kind: Kind, key: &str) -> Vec<(&'static str, String)> {
    match kind {
        Kind::Anthropic => vec![
            ("x-api-key", key.to_string()),
            ("anthropic-version", ANTHROPIC_VERSION.to_string()),
        ],
        Kind::Gemini => vec![("x-goog-api-key", key.to_string())],
        Kind::Openai | Kind::OpenaiCompatible => vec![("authorization", format!("Bearer {key}"))],
    }
}

/// `{"data": [{"id", "display_name", "capabilities": {"image_input": {"supported"}}}]}`
fn anthropic(answer: &Value) -> Option<Vec<Model>> {
    entries(answer, "data", |entry| {
        let id = entry.get("id")?.as_str()?;
        let name = entry.get("display_name").and_then(Value::as_str);
        let images = entry.pointer("/capabilities/image_input/supported");
        Some(model(id, name, images.and_then(Value::as_bool)))
    })
}

/// `{"data": [{"id"}]}`, from OpenAI and every OpenAI-compatible server.
fn openai(answer: &Value) -> Option<Vec<Model>> {
    entries(answer, "data", |entry| {
        let id = entry.get("id")?.as_str()?;
        let name = entry.get("name").and_then(Value::as_str);
        Some(model(id, name, None))
    })
}

/// `{"models": [{"name": "models/…", "displayName", "supportedGenerationMethods"}]}`; only models
/// that generate content, not embedding models.
fn gemini(answer: &Value) -> Option<Vec<Model>> {
    entries(answer, "models", |entry| {
        let methods = entry.get("supportedGenerationMethods")?.as_array()?;
        methods
            .iter()
            .any(|method| method == "generateContent")
            .then_some(())?;
        let id = entry.get("name")?.as_str()?;
        let name = entry.get("displayName").and_then(Value::as_str);
        Some(model(id.strip_prefix("models/").unwrap_or(id), name, None))
    })
}

/// The list under `field`, each entry read by `read`; an entry it cannot read is left out.
fn entries(
    answer: &Value,
    field: &str,
    read: impl Fn(&Value) -> Option<Model>,
) -> Option<Vec<Model>> {
    let list = answer.get(field)?.as_array()?;
    Some(list.iter().filter_map(read).take(MOST_MODELS).collect())
}

fn model(id: &str, name: Option<&str>, reads_images: Option<bool>) -> Model {
    let name = name.filter(|name| !name.trim().is_empty()).unwrap_or(id);
    Model {
        id: id.to_string(),
        name: name.to_string(),
        reads_images,
    }
}

#[cfg(test)]
mod tests;
