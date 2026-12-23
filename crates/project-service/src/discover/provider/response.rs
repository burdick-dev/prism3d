//! Normalize only the web listings from the requested provider. An image,
//! answer or related query at the top level does not belong to a listing.

use std::collections::HashSet;

use serde::Serialize;
use serde_json::Value;
use url::Url;

use super::super::communities::contains_host;
use super::searxng::EngineSelection;
use super::{Failure, PAGE_SIZE, Provider, SearchResults, images, text};
use crate::MAX_IMPORT_TEXT_BYTES;
use crate::library::credential_free_http_url;

#[derive(Serialize)]
pub struct ResultItem {
    title: String,
    url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    listing_profile_id: Option<String>,
    domain: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    engine_count: Option<usize>,
    snippet: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    details: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    thumbnail_url: Option<String>,
    images: Vec<String>,
}

pub(super) fn normalize(
    provider: Provider,
    bytes: &[u8],
    domains: &[String],
    page: u8,
    engines: Option<&EngineSelection<'_>>,
) -> Result<SearchResults, Failure> {
    let body: Value =
        serde_json::from_slice(bytes).map_err(|_malformed_reply| Failure::UnexpectedReply)?;
    if !body["error"].is_null() {
        return Err(Failure::UnexpectedReply);
    }
    let hits = hits(provider, &body)?;
    let mut seen = HashSet::new();
    let limit = match provider {
        Provider::Brave | Provider::Tavily => PAGE_SIZE,
        Provider::Searxng | Provider::Serper => 100,
    };
    let results: Vec<_> = hits
        .iter()
        .filter_map(|hit| listing(provider, hit, domains))
        .filter(|item| seen.insert(item.url.clone()))
        .take(limit)
        .collect();
    let (partial, failed_engines) = partial_results(provider, &body, results.is_empty(), engines)?;
    Ok(SearchResults {
        contacted: true,
        next_page: next_page(provider, page, &body, hits),
        results,
        partial,
        failed_engines,
    })
}

fn partial_results(
    provider: Provider,
    body: &Value,
    no_usable_matches: bool,
    engines: Option<&EngineSelection<'_>>,
) -> Result<(bool, Vec<String>), Failure> {
    let Some(reports) = body["unresponsive_engines"]
        .as_array()
        .filter(|reports| provider == Provider::Searxng && !reports.is_empty())
    else {
        return Ok((false, Vec::new()));
    };
    // Off-site hits don't make a partial reply usable. Let the person retry
    // or switch providers instead of presenting an empty page of matches.
    if no_usable_matches {
        return Err(Failure::Unavailable);
    }
    let failed = engines.map_or_else(Vec::new, |engines| engines.reported_failures(reports));
    Ok((true, failed))
}

fn next_page(provider: Provider, page: u8, body: &Value, hits: &[Value]) -> Option<u8> {
    if page >= provider.last_page() {
        return None;
    }
    match provider {
        // SearXNG supplies no reliable total. Only an empty raw page signals the end.
        Provider::Searxng if !hits.is_empty() => Some(page + 1),
        // Brave can have more matches even if this entire page was out of scope.
        Provider::Brave if body["query"]["more_results_available"] == true => Some(page + 1),
        _ => None,
    }
}

fn hits(provider: Provider, body: &Value) -> Result<&[Value], Failure> {
    let rows = match provider {
        Provider::Searxng | Provider::Tavily => &body["results"],
        // Brave can omit the whole web section on a valid empty page.
        Provider::Brave if empty_brave_page(body) => return Ok(&[]),
        Provider::Brave => &body["web"]["results"],
        Provider::Serper => return serper_hits(body),
    };
    rows.as_array()
        .map(Vec::as_slice)
        .ok_or(Failure::UnexpectedReply)
}

fn empty_brave_page(body: &Value) -> bool {
    body["web"].is_null()
        && (body["type"] == "search" || body["query"]["more_results_available"] == false)
}

fn serper_hits(body: &Value) -> Result<&[Value], Failure> {
    if !body["message"].is_null() || body["statusCode"].as_u64().is_some_and(|s| s != 200) {
        return Err(Failure::UnexpectedReply);
    }
    match body.get("organic") {
        Some(rows) => rows
            .as_array()
            .map(Vec::as_slice)
            .ok_or(Failure::UnexpectedReply),
        None if completed_serper_search(body) => Ok(&[]),
        None => Err(Failure::UnexpectedReply),
    }
}

// A bare 200 or an unrelated response must not validate a draft API key.
fn completed_serper_search(body: &Value) -> bool {
    let params = &body["searchParameters"];
    params["type"] == "search"
        && params["q"].as_str().is_some_and(|q| !q.trim().is_empty())
        && body["credits"].is_u64()
}

fn listing_url(provider: Provider, hit: &Value) -> Option<Url> {
    let link = if provider == Provider::Serper {
        "link"
    } else {
        "url"
    };
    let url = credential_free_http_url(hit[link].as_str()?)?;
    if url.port().is_some() || url.as_str().len() > MAX_IMPORT_TEXT_BYTES {
        return None;
    }
    Some(url)
}

fn listing(provider: Provider, hit: &Value, domains: &[String]) -> Option<ResultItem> {
    let mut url = listing_url(provider, hit)?;
    let host = url.host_str()?;
    let domain = domains
        .iter()
        .filter(|d| contains_host(d, host))
        .max_by_key(|d| d.len())?
        .clone();
    let listing_profile_id = makerworld_profile(&url);
    if listing_profile_id.is_none() {
        url.set_fragment(None);
    }
    let title = text::plain(hit["title"].as_str()?);
    if title.is_empty() {
        return None;
    }
    let (snippet, details) = text::excerpts(provider, hit);
    let images = images::previews(provider, hit);
    Some(ResultItem {
        title: title.chars().take(200).collect(),
        url: url.into(),
        listing_profile_id,
        domain,
        engine_count: engine_count(provider, hit),
        snippet,
        details,
        thumbnail_url: images.first().cloned(),
        images,
    })
}

fn engine_count(provider: Provider, hit: &Value) -> Option<usize> {
    if provider != Provider::Searxng {
        return None;
    }
    let engines: HashSet<_> = hit["engines"]
        .as_array()?
        .iter()
        .filter_map(Value::as_str)
        .filter(|name| !name.is_empty())
        .collect();
    (engines.len() > 1).then_some(engines.len())
}

// This anchor selects a print profile, not just a scroll position. Keep it
// in the result identity and listing link without resolving it on the site.
fn makerworld_profile(url: &Url) -> Option<String> {
    if !matches!(url.host_str()?, "makerworld.com" | "www.makerworld.com")
        || !url.path().contains("/models/")
    {
        return None;
    }
    let id = url.fragment()?.strip_prefix("profileId-")?;
    (1..=20)
        .contains(&id.len())
        .then_some(id)
        .filter(|id| id.bytes().all(|b| b.is_ascii_digit()))
        .map(str::to_owned)
}
