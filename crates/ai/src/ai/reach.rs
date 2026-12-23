//! Reaching an AI provider under ADR 0027's network rules. A person's address is resolved once,
//! checked, and then the only place connected to: a name that is not on the person's network may
//! not lead to a private address, and plain HTTP goes only to private addresses. A redirect is followed only on the same scheme, host and port, so
//! HTTPS is never given up and no other host is reached. Each answer is capped in size and time.

use std::net::SocketAddr;
use std::time::Duration;

use reqwest::StatusCode;
use reqwest::header::HeaderMap;
use reqwest::header::LOCATION;
use serde_json::Value;
use url::Host;
use url::Url;

use super::provider::private_ip;

mod events;
mod unreached;

const MOST_REDIRECTS: usize = 3;

/// How many times its usual time a model is given to read a file.
pub const READING_TIMES: u32 = 10;

/// Where the native providers' APIs are, how long a provider may take, and how much it may send.
#[derive(Clone, Debug)]
pub struct Reach {
    pub endpoints: Endpoints,
    pub timeout: Duration,
    pub most_bytes: usize,
}

#[derive(Clone, Debug)]
pub struct Endpoints {
    pub anthropic: String,
    pub openai: String,
    pub gemini: String,
    pub xai: String,
    /// OpenAI's accounts service, where Sign in with ChatGPT signs in and refreshes.
    pub chatgpt_auth: String,
}

impl Default for Reach {
    fn default() -> Self {
        Self {
            endpoints: Endpoints {
                anthropic: "https://api.anthropic.com/v1".to_string(),
                openai: "https://api.openai.com/v1".to_string(),
                gemini: "https://generativelanguage.googleapis.com/v1beta".to_string(),
                // xAI's API reference (docs.grok.com) names this host for inference and models.
                xai: "https://api.grok.com/v1".to_string(),
                chatgpt_auth: "https://auth.openai.com".to_string(),
            },
            timeout: Duration::from_secs(30),
            // OpenRouter's list of several hundred models, with descriptions, is a few MiB.
            most_bytes: 8 * 1024 * 1024,
        }
    }
}

/// Why a provider was not reached, or its answer not used. Nothing is saved after any of these.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    Unreachable,
    Timeout,
    Redirect,
    Private,
    PublicHttp,
    NotLocal,
    Key,
    Status,
    Answer,
    /// The ChatGPT plan does not let other apps use it.
    PlanNotShared,
    /// The ChatGPT plan's usage for Prism3D is used up for now.
    UsageLimit,
    /// The saved ChatGPT sign-in is no longer accepted.
    SignInAgain,
    /// The model did not take the file: it reads no images, say, or no PDFs.
    FileRefused,
    /// The model answered, but not with what it was asked for.
    Reply,
}

impl Failure {
    pub fn code(self) -> &'static str {
        match self {
            Self::Unreachable => "unreachable",
            Self::Timeout => "timeout",
            Self::Redirect => "redirect",
            Self::Private => "private_address",
            Self::PublicHttp => "public_http",
            Self::NotLocal => "not_local",
            Self::Key => "key_refused",
            Self::Status => "provider_error",
            Self::Answer => "answer",
            Self::PlanNotShared => "plan_not_shared",
            Self::UsageLimit => "usage_limit",
            Self::SignInAgain => "sign_in_again",
            Self::FileRefused => "file_refused",
            Self::Reply => "unreadable_answer",
        }
    }

    pub fn message(self) -> &'static str {
        match self {
            Self::Unreachable => {
                "This address could not be reached. Check the address and your connection."
            }
            Self::Timeout => "The provider did not answer in time.",
            Self::Redirect => {
                "The provider redirected to another host, or from HTTPS to HTTP. The redirect was not followed."
            }
            Self::Private => {
                "This address leads to a private network address, so it was not contacted. If the \
                 server is on your network, enter its local address and confirm it."
            }
            Self::PublicHttp => {
                "This address leads to a public network address, so it was not contacted over \
                 plain HTTP. Use HTTPS."
            }
            Self::NotLocal => "A shared local service must resolve only to private addresses.",
            Self::Key => "The provider refused this key. Check the key and enter it again.",
            Self::Status => "The provider answered with an error.",
            Self::Answer => "The provider's answer was not a list of models.",
            Self::PlanNotShared => "Your ChatGPT plan can't be used by other apps.",
            Self::UsageLimit => "Your ChatGPT plan's usage limit for Prism3D is reached.",
            Self::SignInAgain => "ChatGPT no longer accepts this sign-in. Sign in again.",
            Self::FileRefused => "The model could not read this file.",
            Self::Reply => "The model's answer could not be read.",
        }
    }
}

/// A confirmed host may only be shared if it stays local, even over HTTPS.
#[derive(Clone, Copy)]
pub enum Network {
    Public,
    SharedLocal,
    Trusted,
}

impl Network {
    pub fn provider(allow_private: bool, key: Option<&str>) -> Self {
        match (allow_private, key) {
            (false, _) => Self::Public,
            (true, None) => Self::SharedLocal,
            (true, Some(_)) => Self::Trusted,
        }
    }
}

pub struct Destination<'a> {
    pub url: &'a str,
    pub network: Network,
}

/// What a request sends: a GET, or a form or JSON, which is never sent on to a redirect.
#[derive(Clone, Copy)]
pub enum Sending<'a> {
    Get,
    Form(&'a [(&'a str, &'a str)]),
    Json(&'a Value),
}

/// A provider's answer, failed or not: its status and its body as JSON, `null` when a failure's
/// body is not JSON.
#[derive(Debug)]
pub struct Answer {
    pub status: StatusCode,
    pub body: Value,
}

impl Reach {
    /// A GET of `to`, answered as JSON.
    pub async fn get_json(
        &self,
        to: &Destination<'_>,
        headers: HeaderMap,
    ) -> Result<Value, Failure> {
        let answer = self.ask(to, headers, Sending::Get).await?;
        answered(answer.status)?;
        Ok(answer.body)
    }

    /// `sending` to `to`, with the answer as it came, a failed one included.
    pub async fn ask(
        &self,
        to: &Destination<'_>,
        headers: HeaderMap,
        sending: Sending<'_>,
    ) -> Result<Answer, Failure> {
        self.ask_within(self.timeout, to, headers, sending).await
    }

    /// `sending` to `to` as [`Self::ask`] does, given [`READING_TIMES`] as long: a model reading a
    /// file takes far longer than a list.
    pub async fn ask_reading(
        &self,
        to: &Destination<'_>,
        headers: HeaderMap,
        sending: Sending<'_>,
    ) -> Result<Answer, Failure> {
        let within = self.timeout * READING_TIMES;
        self.ask_within(within, to, headers, sending).await
    }

    async fn ask_within(
        &self,
        within: Duration,
        to: &Destination<'_>,
        headers: HeaderMap,
        sending: Sending<'_>,
    ) -> Result<Answer, Failure> {
        tokio::time::timeout(within, self.fetch(to, headers, sending))
            .await
            .map_err(|_elapsed| Failure::Timeout)?
    }

    async fn fetch(
        &self,
        to: &Destination<'_>,
        headers: HeaderMap,
        sending: Sending<'_>,
    ) -> Result<Answer, Failure> {
        let mut url = Url::parse(to.url).map_err(|_not_an_address| Failure::Unreachable)?;
        let client = pinned_client(&url, to.network).await?;
        for _ in 0..=MOST_REDIRECTS {
            let response = request(&client, &url, headers.clone(), sending)
                .send()
                .await
                .map_err(unreached::request)?;
            match (redirect(&url, &response)?, sending) {
                (Some(next), Sending::Get) => url = next,
                (Some(_), Sending::Form(_) | Sending::Json(_)) => return Err(Failure::Redirect),
                (None, _) => return read(response, self.most_bytes).await,
            }
        }
        Err(Failure::Redirect)
    }
}

fn request(
    client: &reqwest::Client,
    url: &Url,
    headers: HeaderMap,
    sending: Sending<'_>,
) -> reqwest::RequestBuilder {
    match sending {
        Sending::Get => client.get(url.clone()).headers(headers),
        Sending::Form(form) => client.post(url.clone()).headers(headers).form(form),
        Sending::Json(body) => client.post(url.clone()).headers(headers).json(body),
    }
}

/// A client that connects only to the addresses `url`'s host resolved to now, once checked.
async fn pinned_client(url: &Url, network: Network) -> Result<reqwest::Client, Failure> {
    let (name, found) = addresses(url).await?;
    allowed(&found, network)?;
    plain_http_allowed(url, &found)?;
    let builder = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .no_proxy();
    let builder = match name {
        Some(name) => builder.resolve_to_addrs(name, &found),
        None => builder,
    };
    builder.build().map_err(unreached::request)
}

/// The host's name, if it is one, and the addresses it is at.
async fn addresses(url: &Url) -> Result<(Option<&str>, Vec<SocketAddr>), Failure> {
    let port = url.port_or_known_default().ok_or(Failure::Unreachable)?;
    match url.host() {
        Some(Host::Domain(name)) => Ok((Some(name), resolve(name, port).await?)),
        Some(Host::Ipv4(ip)) => Ok((None, vec![SocketAddr::new(ip.into(), port)])),
        Some(Host::Ipv6(ip)) => Ok((None, vec![SocketAddr::new(ip.into(), port)])),
        None => Err(Failure::Unreachable),
    }
}

async fn resolve(name: &str, port: u16) -> Result<Vec<SocketAddr>, Failure> {
    // No address at all leaves the client nothing to connect to: unreachable, as a failed lookup.
    let found = tokio::net::lookup_host((name, port))
        .await
        .map_err(unreached::lookup)?;
    Ok(found.collect())
}

/// Check every result before pinning the client, not just the first address.
fn allowed(found: &[SocketAddr], network: Network) -> Result<(), Failure> {
    if found.is_empty() {
        return Err(Failure::Unreachable);
    }
    let public = |at: &SocketAddr| {
        let ip = at.ip().to_canonical();
        !(private_ip(ip) || ip.is_unspecified() || ip.is_multicast())
    };
    match network {
        Network::Public if !found.iter().all(public) => Err(Failure::Private),
        Network::SharedLocal if !found.iter().all(|at| private_ip(at.ip())) => {
            Err(Failure::NotLocal)
        }
        _ => Ok(()),
    }
}

/// Plain HTTP only to private addresses: a confirmed local name that resolves to a public one
/// sends nothing, a key included, unencrypted across the internet.
pub fn plain_http_allowed(url: &Url, found: &[SocketAddr]) -> Result<(), Failure> {
    let private = |at: &SocketAddr| private_ip(at.ip().to_canonical());
    if url.scheme() != "http" || found.iter().all(private) {
        Ok(())
    } else {
        Err(Failure::PublicHttp)
    }
}

/// Where a redirect leads, if the answer is one: only on the same scheme, host and port.
fn redirect(from: &Url, response: &reqwest::Response) -> Result<Option<Url>, Failure> {
    if !response.status().is_redirection() {
        return Ok(None);
    }
    let location = response
        .headers()
        .get(LOCATION)
        .and_then(|value| value.to_str().ok())
        .ok_or(Failure::Redirect)?;
    let next = from
        .join(location)
        .map_err(|_not_an_address| Failure::Redirect)?;
    same_origin(from, &next)
        .then_some(Some(next))
        .ok_or(Failure::Redirect)
}

pub fn same_origin(from: &Url, next: &Url) -> bool {
    from.scheme() == next.scheme()
        && from.host() == next.host()
        && from.port_or_known_default() == next.port_or_known_default()
}

/// The answer, its body read no further than `most_bytes`. A successful answer with a body must be
/// JSON, or a stream of events that ends in a whole response; an empty body, as a revocation
/// answers, reads as `null`.
pub(super) async fn read(
    mut response: reqwest::Response,
    most_bytes: usize,
) -> Result<Answer, Failure> {
    let status = response.status();
    let streamed = events::streamed(response.headers());
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(unreached::request)? {
        body.extend_from_slice(&chunk);
        if body.len() > most_bytes {
            return unread(status);
        }
    }
    if streamed {
        return events::answer(status, &body);
    }
    let body = match serde_json::from_slice(&body) {
        Ok(body) => body,
        Err(_) if status.is_success() && !body.is_empty() => return Err(Failure::Answer),
        Err(_) => Value::Null,
    };
    Ok(Answer { status, body })
}

/// A body too large to read: a failed answer keeps its status, without its body; a successful one
/// is no answer at all.
fn unread(status: StatusCode) -> Result<Answer, Failure> {
    match status.is_success() {
        true => Err(Failure::Answer),
        false => Ok(Answer {
            status,
            body: Value::Null,
        }),
    }
}

/// A refused key, or any other failure the provider answers with.
pub fn answered(status: StatusCode) -> Result<(), Failure> {
    match status {
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => Err(Failure::Key),
        status if !status.is_success() => Err(Failure::Status),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests;
