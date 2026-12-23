//! Limit the imported excerpt independently of the longer search-only preview.

use serde_json::Value;

use super::Provider;

pub(super) fn excerpts(provider: Provider, hit: &Value) -> (Option<String>, Option<String>) {
    let field = match provider {
        Provider::Searxng | Provider::Tavily => "content",
        Provider::Brave => "description",
        Provider::Serper => "snippet",
    };
    let mut text = plain(hit[field].as_str().unwrap_or_default());
    let snippet = (!text.is_empty()).then(|| text.chars().take(400).collect::<String>());
    if provider == Provider::Brave {
        append_extras(&mut text, &hit["extra_snippets"]);
    }
    let details: String = text.chars().take(2000).collect();
    let longer = !details.is_empty() && snippet.as_ref() != Some(&details);
    (snippet, longer.then_some(details))
}

fn append_extras(text: &mut String, extras: &Value) {
    let Some(extras) = extras.as_array() else {
        return;
    };
    let paragraphs = extras
        .iter()
        .filter_map(Value::as_str)
        .take(5)
        .map(plain)
        .filter(|extra| !extra.is_empty());
    for extra in paragraphs {
        if text.contains(&extra) {
            continue;
        }
        if !text.is_empty() {
            text.push_str("\n\n");
        }
        text.push_str(&extra);
    }
}

pub(super) fn plain(raw: &str) -> String {
    if !raw.contains(['<', '&']) && !raw.chars().any(char::is_control) {
        return raw.trim().to_owned();
    }
    crate::description::plain_text(raw)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}
