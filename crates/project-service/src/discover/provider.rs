//! Translate the two hosted web-search APIs into the same transient result format.

use std::collections::HashSet;
use std::time::Duration;

use reqwest::Client;
use reqwest::Response;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;
use url::Url;

use super::communities::contains_host;

const BRAVE: &str = "https://api.search.brave.com/res/v1/web/search";
const BRAVE_IMAGE_HOST: &str = "imgs.search.brave.com";
const MOJEEK: &str = "https://api.mojeek.com/search";
const MAX_REPLY: usize = 512 * 1024;

#[derive(Clone, Copy, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    Brave,
    Mojeek,
}

impl Provider {
    pub fn id(self) -> &'static str {
        match self {
            Self::Brave => "brave",
            Self::Mojeek => "mojeek",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        [Self::Brave, Self::Mojeek]
            .into_iter()
            .find(|p| p.id() == id)
    }
}

#[derive(Serialize)]
pub struct Choice {
    id: Provider,
    name: &'static str,
    key_url: &'static str,
    terms_url: &'static str,
}

pub fn choices() -> [Choice; 2] {
    [
        Choice {
            id: Provider::Brave,
            name: "Brave Search",
            key_url: "https://api-dashboard.search.brave.com/documentation/quickstart",
            terms_url: "https://api-dashboard.search.brave.com/documentation/resources/terms-of-service",
        },
        Choice {
            id: Provider::Mojeek,
            name: "Mojeek",
            key_url: "https://docs.mojeek.com/quickstart",
            terms_url: "https://www.mojeek.com/about/legal/api-terms.html",
        },
    ]
}

#[derive(Deserialize)]
struct Hit {
    title: String,
    url: String,
    #[serde(alias = "desc")]
    description: Option<String>,
    thumbnail: Option<Value>,
}

#[derive(Serialize)]
pub struct ResultItem {
    title: String,
    url: String,
    domain: String,
    snippet: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    thumbnail_url: Option<String>,
}

#[derive(Debug)]
pub enum Failure {
    ScopeTooLong,
    KeyRejected,
    Limit,
    Unavailable,
}

#[derive(Clone)]
pub struct WebSearch {
    http: Client,
    brave: String,
    mojeek: String,
}

impl WebSearch {
    pub fn new() -> Result<Self, reqwest::Error> {
        Ok(Self {
            http: Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .timeout(Duration::from_secs(8))
                .build()?,
            brave: BRAVE.into(),
            mojeek: MOJEEK.into(),
        })
    }

    #[cfg(test)]
    pub fn fixture(base: &str) -> Self {
        Self {
            brave: format!("{base}/brave"),
            mojeek: format!("{base}/mojeek"),
            ..Self::new().unwrap()
        }
    }

    pub async fn search(
        &self,
        provider: Provider,
        key: &str,
        query: &str,
        domains: &[String],
    ) -> Result<Vec<ResultItem>, Failure> {
        // Community domains are query inputs, never destinations.
        let request = match provider {
            Provider::Brave => {
                let scopes: Vec<_> = domains.iter().map(|site| format!("site:{site}")).collect();
                let q = format!("{query} ({})", scopes.join(" OR "));
                if q.chars().count() > 600 || q.split_whitespace().count() > 75 {
                    return Err(Failure::ScopeTooLong);
                }
                let mut token = reqwest::header::HeaderValue::from_str(key)
                    .map_err(|_| Failure::KeyRejected)?;
                token.set_sensitive(true);
                self.http
                    .get(&self.brave)
                    .header("X-Subscription-Token", token)
                    .query(&[
                        ("q", q.as_str()),
                        ("count", "10"),
                        ("result_filter", "web"),
                        ("text_decorations", "false"),
                        ("spellcheck", "false"),
                        ("safesearch", "strict"),
                    ])
            }
            Provider::Mojeek => {
                let scopes: Vec<_> = domains.iter().map(|site| format!(".{site}")).collect();
                self.http.get(&self.mojeek).query(&[
                    ("api_key", key),
                    ("q", query),
                    ("fi", &scopes.join(",")),
                    ("fmt", "json"),
                    ("safe", "1"),
                ])
            }
        };
        // Neither the request URL (which may contain a key) nor the response is logged.
        let response = request.send().await.map_err(|_| Failure::Unavailable)?;
        let bytes = read_response(response).await?;
        let hits = parse(provider, &bytes)?;
        Ok(scoped_results(provider, hits, domains))
    }
}

async fn read_response(mut response: Response) -> Result<Vec<u8>, Failure> {
    match response.status().as_u16() {
        200 => {}
        401 | 403 => return Err(Failure::KeyRejected),
        429 => return Err(Failure::Limit),
        _ => return Err(Failure::Unavailable),
    }
    let mut bytes = Vec::new();
    while let Some(part) = response.chunk().await.map_err(|_| Failure::Unavailable)? {
        if bytes.len() + part.len() > MAX_REPLY {
            return Err(Failure::Unavailable);
        }
        bytes.extend_from_slice(&part);
    }
    Ok(bytes)
}

fn parse(provider: Provider, bytes: &[u8]) -> Result<Vec<Hit>, Failure> {
    #[derive(Deserialize)]
    struct Brave {
        web: Option<Results>,
    }
    #[derive(Deserialize)]
    struct Mojeek {
        response: MojeekResponse,
    }
    #[derive(Deserialize)]
    struct MojeekResponse {
        status: String,
        #[serde(flatten)]
        results: Results,
    }
    #[derive(Default, Deserialize)]
    struct Results {
        #[serde(default)]
        results: Vec<Hit>,
    }
    match provider {
        Provider::Brave => serde_json::from_slice::<Brave>(bytes)
            .map(|b| b.web.unwrap_or_default().results)
            .map_err(|_| Failure::Unavailable),
        Provider::Mojeek => {
            let found = serde_json::from_slice::<Mojeek>(bytes)
                .map_err(|_| Failure::Unavailable)?
                .response;
            match found.status.as_str() {
                "OK" => Ok(found.results.results),
                "Access Denied: invalid key/password" => Err(Failure::KeyRejected),
                "ERROR: Daily Limit Reached" => Err(Failure::Limit),
                _ => Err(Failure::Unavailable),
            }
        }
    }
}

fn scoped_results(provider: Provider, hits: Vec<Hit>, domains: &[String]) -> Vec<ResultItem> {
    let mut seen = HashSet::new();
    hits.into_iter()
        .filter_map(|hit| {
            let mut url = Url::parse(&hit.url).ok()?;
            let title = hit.title.trim();
            if title.is_empty() || !web_link(&url) {
                return None;
            }
            let host = url.host_str()?;
            let domain = domains
                .iter()
                .filter(|d| contains_host(d, host))
                .max_by_key(|d| d.len())?
                .clone();
            url.set_fragment(None);
            let url: String = url.into();
            if !seen.insert(url.clone()) {
                return None;
            }
            Some(ResultItem {
                title: title.chars().take(200).collect(),
                url,
                domain,
                snippet: hit
                    .description
                    .map(|s| s.trim().chars().take(400).collect::<String>())
                    .filter(|s| !s.is_empty()),
                thumbnail_url: match provider {
                    Provider::Brave => hit.thumbnail.as_ref().and_then(brave_thumbnail),
                    Provider::Mojeek => None,
                },
            })
        })
        .take(10)
        .collect()
}

/// Use Brave's served preview only, not the original image or a site logo.
fn brave_thumbnail(thumbnail: &Value) -> Option<String> {
    if thumbnail.get("logo").and_then(Value::as_bool) == Some(true) {
        return None;
    }
    brave_preview_url(thumbnail.get("src")?.as_str()?)
        .filter(|url| url.len() <= crate::MAX_IMPORT_TEXT_BYTES)
}

pub(crate) fn brave_preview_url(src: &str) -> Option<String> {
    let url = Url::parse(src).ok()?;
    let from_brave = url.scheme() == "https" && url.host_str() == Some(BRAVE_IMAGE_HOST);
    (from_brave && web_link(&url)).then(|| url.into())
}

fn web_link(url: &Url) -> bool {
    matches!(url.scheme(), "https" | "http")
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none()
}

#[cfg(test)]
mod tests {
    mod preview;

    use super::Provider;
    use super::parse;
    use super::scoped_results;
    use serde_json::json;

    #[test]
    fn only_brave_served_preview_urls_are_exposed_as_thumbnails() {
        let preview = "https://imgs.search.brave.com/model-preview";
        let thumbnails = [
            json!({"src":preview, "original":"https://images.printables.com/full-image"}),
            json!({"src":preview, "logo":true}),
            json!({"src":"https://images.printables.com/direct.jpg"}),
            json!({"src":"https://imgs.search.brave.com.example/preview"}),
            json!({"src":"http://imgs.search.brave.com/preview"}),
            json!({"src":"https://imgs.search.brave.com:444/preview"}),
            json!({"src":"https://user@imgs.search.brave.com/preview"}),
            json!({"original":"https://images.printables.com/full-image"}),
            json!({"src":42}),
            json!("malformed optional metadata"),
        ];
        let hits: Vec<_> = thumbnails.into_iter().enumerate().map(|(i, thumbnail)| json!({
            "title":"Model", "url":format!("https://www.printables.com/model/{i}"), "thumbnail":thumbnail
        })).collect();
        let brave = json!({"web":{"results":hits}}).to_string();
        let result = scoped_results(
            Provider::Brave,
            parse(Provider::Brave, brave.as_bytes()).unwrap(),
            &["printables.com".into()],
        );
        let result = serde_json::to_value(result).unwrap();
        assert_eq!(result[0]["thumbnail_url"], preview);
        let cards = result.as_array().unwrap();
        assert_eq!(cards.len(), hits.len());
        for item in &cards[1..] {
            assert!(item.get("thumbnail_url").is_none());
        }
        let mojeek = json!({"response":{"status":"OK","results":&hits[..1]}}).to_string();
        let result = scoped_results(
            Provider::Mojeek,
            parse(Provider::Mojeek, mojeek.as_bytes()).unwrap(),
            &["printables.com".into()],
        );
        assert!(
            serde_json::to_value(&result[0])
                .unwrap()
                .get("thumbnail_url")
                .is_none()
        );
    }

    #[test]
    fn only_selected_hosts_and_web_links_survive_either_response() {
        let hits = r#"[
            {"title":"Clip","url":"https://www.printables.com/model/1","description":"Model excerpt"},
            {"title":"Repeat","url":"https://www.printables.com/model/1#other"},
            {"title":"Wrong domain","url":"https://printables.com.example/model/2"},
            {"title":"Non-web","url":"ftp://printables.com/model/3"},
            {"title":"Other model site","url":"https://makerworld.com/en/models/4"},
            {"title":"Lid","url":"https://printables.com/model/5"},
            {"title":"Unexpected port","url":"https://printables.com:5000/model/6"},
            {"title":"No credentials in results","url":"https://user:secret@printables.com/model/6"}
        ]"#;
        for (provider, payload) in [
            (
                Provider::Brave,
                format!(r#"{{"web":{{"results":{hits}}}}}"#),
            ),
            (
                Provider::Mojeek,
                format!(r#"{{"response":{{"status":"OK","results":{hits}}}}}"#),
            ),
        ] {
            let results = scoped_results(
                provider,
                parse(provider, payload.as_bytes()).unwrap(),
                &["printables.com".into()],
            );
            let titles: Vec<_> = results.iter().map(|result| result.title.as_str()).collect();
            assert_eq!(titles, ["Clip", "Lid"]);
            assert_eq!(results[0].snippet.as_deref(), Some("Model excerpt"));
            assert_eq!(results[1].snippet, None);
        }
    }

    #[test]
    fn mojeek_response_status_can_report_failure_even_with_http_success() {
        use super::Failure;

        for (payload, expected) in [
            (
                r#"{"response":{"status":"ERROR: Daily Limit Reached"}}"#,
                Failure::Limit,
            ),
            (
                r#"{"response":{"status":"Access Denied: invalid key/password","results":[]}}"#,
                Failure::KeyRejected,
            ),
            (
                r#"{"response":{"status":"ERROR: service unavailable"}}"#,
                Failure::Unavailable,
            ),
        ] {
            let failure = parse(Provider::Mojeek, payload.as_bytes()).err().unwrap();
            assert_eq!(
                std::mem::discriminant(&failure),
                std::mem::discriminant(&expected)
            );
        }
    }
}
