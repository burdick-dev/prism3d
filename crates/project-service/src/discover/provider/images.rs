//! A preview is an already-served Brave proxy image, never an original URL.

use serde_json::Value;
use url::Url;

use super::Provider;
use crate::MAX_IMPORT_TEXT_BYTES;
use crate::library::credential_free_http_url;

const MAX_IMAGES: usize = 6;

pub(super) fn previews(provider: Provider, hit: &Value) -> Vec<String> {
    if logo(hit) {
        return vec![];
    }
    match provider {
        Provider::Searxng => distinct([&hit["thumbnail"], &hit["img_src"]]),
        Provider::Brave if logo(&hit["thumbnail"]) => vec![],
        Provider::Brave => distinct([&hit["thumbnail"]["src"]]),
        Provider::Tavily => distinct(hit["images"].as_array().into_iter().flatten()),
        Provider::Serper => distinct([&hit["imageUrl"]]),
    }
}

fn distinct<'a>(candidates: impl IntoIterator<Item = &'a Value>) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    candidates
        .into_iter()
        .filter(|value| !logo(value))
        .filter_map(|value| {
            value
                .as_str()
                .or_else(|| value["src"].as_str())
                .or_else(|| value["url"].as_str())
        })
        .filter_map(preview)
        .filter(|url| seen.insert(photo_id(url)))
        .take(MAX_IMAGES)
        .map(String::from)
        .collect()
}

fn logo(item: &Value) -> bool {
    ["logo", "is_logo", "isLogo"].iter().any(|field| {
        item.get(field)
            .is_some_and(|flag| flag != false && !flag.is_null())
    })
}

pub(super) fn preview(src: &str) -> Option<Url> {
    let mut url = credential_free_http_url(src)?;
    url.set_fragment(None);
    if !from_brave_proxy(&url)
        || url.as_str().len() > MAX_IMPORT_TEXT_BYTES
        || logo_path(url.path())
    {
        return None;
    }
    Some(url)
}

fn from_brave_proxy(url: &Url) -> bool {
    url.scheme() == "https"
        && url.host_str() == Some("imgs.search.brave.com")
        && url.port().is_none()
}

fn logo_path(path: &str) -> bool {
    path.split(['/', '-', '_', '.']).any(|word| {
        matches!(
            word.to_ascii_lowercase().as_str(),
            "logo" | "logos" | "favicon"
        )
    })
}

// Ignore resize suffixes and parameters for identity only. Other parameters may select
// different pictures, and the URL returned to the browser stays intact.
fn photo_id(url: &Url) -> String {
    let mut id = url.clone();
    if let Some(path) = without_size(url.path()) {
        id.set_path(&path);
    }
    id.set_query(None);
    let pairs = url.query_pairs().filter(|(name, _)| {
        !matches!(
            name.as_ref(),
            "w" | "h" | "width" | "height" | "size" | "resize"
        )
    });
    id.query_pairs_mut().extend_pairs(pairs).finish();
    id.into()
}

fn without_size(path: &str) -> Option<String> {
    let (prefix, tail) = path.rsplit_once(['-', '_'])?;
    let (size, extension) = tail.split_at(tail.find('.').unwrap_or(tail.len()));
    let (width, height) = size.split_once('x')?;
    [width, height]
        .iter()
        .all(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
        .then(|| format!("{prefix}{extension}"))
}
