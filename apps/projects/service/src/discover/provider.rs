//! Each explicit search goes to one fixed endpoint and returns one transient page.

use std::time::Duration;

use reqwest::{Client, RequestBuilder, Response, header::HeaderValue};
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::valid_key;

mod images;
mod response;
pub(super) mod searxng;
mod text;
pub use response::ResultItem;
use response::normalize;

#[cfg(test)]
mod tests;

const MAX_REPLY: usize = 512 * 1024;
const PAGE_SIZE: usize = 20;
// Searches are interactive and aren't retried; stop waiting for an unresponsive provider.
const SEARCH_PROVIDER_TIMEOUT: Duration = Duration::from_secs(8);

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    Searxng,
    Brave,
    Tavily,
    Serper,
}

impl Provider {
    pub fn id(self) -> &'static str {
        match self {
            Self::Searxng => "searxng",
            Self::Brave => "brave",
            Self::Tavily => "tavily",
            Self::Serper => "serper",
        }
    }

    fn last_page(self) -> u8 {
        match self {
            Self::Searxng | Self::Brave => 10,
            Self::Tavily | Self::Serper => 1,
        }
    }
}

#[derive(Default, Serialize)]
pub struct SearchResults {
    // An operator-only query returns an empty page without verifying a connection.
    #[serde(skip)]
    pub contacted: bool,
    pub results: Vec<ResultItem>,
    pub next_page: Option<u8>,
    pub partial: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub failed_engines: Vec<String>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Failure {
    ScopeTooLong,
    InvalidPage,
    KeyRejected,
    Limit,
    Unavailable,
    UnexpectedReply,
}

#[derive(Clone)]
pub struct WebSearch {
    http: Client,
    local: Option<Client>,
    searxng: String,
    searxng_config: String,
    brave: String,
    tavily: String,
    serper: String,
}

impl WebSearch {
    pub fn new() -> Result<Self, reqwest::Error> {
        Self::with_socket("/run/project-search/searxng.sock".as_ref())
    }

    fn with_socket(path: &std::path::Path) -> Result<Self, reqwest::Error> {
        let client = || {
            Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .retry(reqwest::retry::never())
                .timeout(SEARCH_PROVIDER_TIMEOUT)
        };
        // Never route a hosted request (including its credentials) over the shared socket.
        #[cfg(unix)]
        let local = Some(client().unix_socket(path).build()?);
        #[cfg(not(unix))]
        let local = {
            let _ = path;
            None
        };
        Ok(Self {
            http: client().build()?,
            local,
            // HTTP needs a Host even over a Unix socket. No DNS or TCP is involved.
            searxng: "http://localhost/search".into(),
            searxng_config: "http://localhost/config".into(),
            brave: "https://api.search.brave.com/res/v1/web/search".into(),
            tavily: "https://api.tavily.com/search".into(),
            serper: "https://google.serper.dev/search".into(),
        })
    }

    #[cfg(test)]
    pub fn fixture(base: &str) -> Self {
        let web = Self::new().unwrap();
        Self {
            local: Some(web.http.clone()),
            searxng: format!("{base}/searxng"),
            searxng_config: format!("{base}/config"),
            brave: format!("{base}/brave"),
            tavily: format!("{base}/tavily"),
            serper: format!("{base}/serper"),
            ..web
        }
    }

    pub async fn search_hosted(
        &self,
        provider: Provider,
        key: Option<&str>,
        query: &str,
        domains: &[String],
        page: u8,
    ) -> Result<SearchResults, Failure> {
        Self::search(provider, query, domains, page, None, |terms| {
            self.hosted_request(provider, key, terms, domains, page)
        })
        .await
    }

    pub async fn search_searxng(
        &self,
        engines: searxng::EngineSelection<'_>,
        query: &str,
        domains: &[String],
        page: u8,
    ) -> Result<SearchResults, Failure> {
        Self::search(
            Provider::Searxng,
            query,
            domains,
            page,
            Some(&engines),
            |terms| self.searxng_request(&engines, &scoped_query(terms, domains)?, page),
        )
        .await
    }

    async fn search(
        provider: Provider,
        query: &str,
        domains: &[String],
        page: u8,
        engines: Option<&searxng::EngineSelection<'_>>,
        request: impl FnOnce(&str) -> Result<RequestBuilder, Failure>,
    ) -> Result<SearchResults, Failure> {
        if !(1..=provider.last_page()).contains(&page) {
            return Err(Failure::InvalidPage);
        }
        // Don't pay for a site-wide query if there were only operators.
        let terms = search_terms(query);
        if terms.is_empty() {
            return Ok(SearchResults::default());
        }
        // Do not log the request, response, or errors containing the query.
        let response = request(&terms)?
            .send()
            .await
            .or(Err(Failure::Unavailable))?;
        let bytes = read_response(provider, response).await?;
        normalize(provider, &bytes, domains, page, engines)
    }

    fn hosted_request(
        &self,
        provider: Provider,
        key: Option<&str>,
        terms: &str,
        domains: &[String],
        page: u8,
    ) -> Result<RequestBuilder, Failure> {
        Ok(match provider {
            Provider::Searxng => return Err(Failure::KeyRejected),
            Provider::Brave => self.brave_search(
                sensitive(api_key(key)?)?,
                &scoped_query(terms, domains)?,
                page,
            ),
            Provider::Tavily => self
                .http
                .post(&self.tavily)
                .bearer_auth(api_key(key)?)
                .json(&json!({
                    "query": terms, "include_domains": domains, "search_depth": "basic",
                    "safe_search": true, "max_results": PAGE_SIZE, "include_images": true,
                    "include_answer": false, "include_raw_content": false
                })),
            Provider::Serper => self
                .http
                .post(&self.serper)
                .header("X-API-KEY", sensitive(api_key(key)?)?)
                .json(&json!({"q":scoped_query(terms, domains)?, "safe":"active"})),
        })
    }

    fn brave_search(&self, token: HeaderValue, q: &str, page: u8) -> RequestBuilder {
        self.http
            .get(&self.brave)
            .header("X-Subscription-Token", token)
            .query(&[
                ("q", q),
                ("count", &PAGE_SIZE.to_string()),
                ("offset", &(page - 1).to_string()),
                ("result_filter", "web"),
                ("text_decorations", "false"),
                ("extra_snippets", "true"),
                ("spellcheck", "false"),
                ("safesearch", "strict"),
            ])
    }
}

fn api_key(key: Option<&str>) -> Result<&str, Failure> {
    key.filter(|k| valid_key(k)).ok_or(Failure::KeyRejected)
}

fn sensitive(key: &str) -> Result<HeaderValue, Failure> {
    let mut value = HeaderValue::from_str(key).map_err(|_invalid_header| Failure::KeyRejected)?;
    value.set_sensitive(true);
    Ok(value)
}

// Neither engine selection, language and timeout overrides nor redirects are
// search terms in SearXNG. Only the validated communities may add site filters.
fn search_terms(query: &str) -> String {
    query
        .replace(['(', ')', '|', '"', '\\'], " ")
        .split_whitespace()
        .filter(|word| !word.starts_with(['!', '?', '<', ':']))
        // Allow model scales such as 1:12, not site: or other named operators.
        .filter(|word| !word.contains(':') || word.bytes().all(|b| b.is_ascii_digit() || b == b':'))
        .filter(|word| !word.eq_ignore_ascii_case("or"))
        .collect::<Vec<_>>()
        .join(" ")
}

fn scoped_query(query: &str, domains: &[String]) -> Result<String, Failure> {
    let scopes: Vec<_> = domains.iter().map(|site| format!("site:{site}")).collect();
    let q = format!("{query} ({})", scopes.join(" OR "));
    if q.chars().count() > 600 || q.split_whitespace().count() > 75 {
        return Err(Failure::ScopeTooLong);
    }
    Ok(q)
}

pub(crate) fn brave_preview_url(src: &str) -> Option<String> {
    images::preview(src).map(Into::into)
}

async fn read_response(provider: Provider, mut response: Response) -> Result<Vec<u8>, Failure> {
    match response.status().as_u16() {
        200 => {}
        401 | 403 if provider != Provider::Searxng => return Err(Failure::KeyRejected),
        429 => return Err(Failure::Limit),
        432 | 433 if provider == Provider::Tavily => return Err(Failure::Limit),
        401 | 403 | 500..=599 => return Err(Failure::Unavailable),
        _ => return Err(Failure::UnexpectedReply),
    }
    let mut bytes = Vec::new();
    while let Some(part) = response.chunk().await.or(Err(Failure::Unavailable))? {
        if bytes.len() + part.len() > MAX_REPLY {
            return Err(Failure::UnexpectedReply);
        }
        bytes.extend_from_slice(&part);
    }
    Ok(bytes)
}
