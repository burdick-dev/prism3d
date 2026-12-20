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

const MOST_REDIRECTS: usize = 3;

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
    Key,
    Status,
    Answer,
}

impl Failure {
    pub fn code(self) -> &'static str {
        match self {
            Self::Unreachable => "unreachable",
            Self::Timeout => "timeout",
            Self::Redirect => "redirect",
            Self::Private => "private_address",
            Self::PublicHttp => "public_http",
            Self::Key => "key_refused",
            Self::Status => "provider_error",
            Self::Answer => "answer",
        }
    }

    pub fn message(self) -> &'static str {
        match self {
            Self::Unreachable => {
                "Prism3D could not reach this address. Check the address and your connection."
            }
            Self::Timeout => "The provider did not answer in time.",
            Self::Redirect => {
                "The provider sent Prism3D to another host, or from HTTPS to HTTP. It was not \
                 followed."
            }
            Self::Private => {
                "This address leads to a private network address, so it was not contacted. If the \
                 server is on your network, enter its local address and confirm it."
            }
            Self::PublicHttp => {
                "This address leads to a public network address, so it was not contacted over \
                 plain HTTP. Use HTTPS."
            }
            Self::Key => "The provider refused this key. Check the key and enter it again.",
            Self::Status => "The provider answered with an error.",
            Self::Answer => "The provider's answer was not a list of models.",
        }
    }
}

/// Where a request goes. `any_address` is true for an address the person confirmed on their
/// network and for the native providers' own addresses; otherwise every address the name resolves
/// to must be public.
pub struct Destination<'a> {
    pub url: &'a str,
    pub any_address: bool,
}

impl Reach {
    /// A GET of `to`, answered as JSON.
    pub async fn get_json(
        &self,
        to: &Destination<'_>,
        headers: HeaderMap,
    ) -> Result<Value, Failure> {
        tokio::time::timeout(self.timeout, self.fetch(to, headers))
            .await
            .map_err(|_| Failure::Timeout)?
    }

    async fn fetch(&self, to: &Destination<'_>, headers: HeaderMap) -> Result<Value, Failure> {
        let mut url = Url::parse(to.url).map_err(|_| Failure::Unreachable)?;
        let client = pinned_client(&url, to.any_address).await?;
        for _ in 0..=MOST_REDIRECTS {
            let response = client
                .get(url.clone())
                .headers(headers.clone())
                .send()
                .await
                .map_err(|_| Failure::Unreachable)?;
            match redirect(&url, &response)? {
                Some(next) => url = next,
                None => return read(response, self.most_bytes).await,
            }
        }
        Err(Failure::Redirect)
    }
}

/// A client that connects only to the addresses `url`'s host resolved to now, once checked.
async fn pinned_client(url: &Url, any_address: bool) -> Result<reqwest::Client, Failure> {
    let (name, found) = addresses(url).await?;
    allowed(&found, any_address)?;
    plain_http_allowed(url, &found)?;
    let builder = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .no_proxy();
    let builder = match name {
        Some(name) => builder.resolve_to_addrs(name, &found),
        None => builder,
    };
    builder.build().map_err(|_| Failure::Unreachable)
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
        .map_err(|_| Failure::Unreachable)?;
    Ok(found.collect())
}

/// Every address must be public unless any address is allowed; one that is not public refuses
/// them all, so no connection falls back to it.
pub fn allowed(found: &[SocketAddr], any_address: bool) -> Result<(), Failure> {
    let public = |at: &SocketAddr| {
        let ip = at.ip().to_canonical();
        !(private_ip(ip) || ip.is_unspecified() || ip.is_multicast())
    };
    if any_address || found.iter().all(public) {
        Ok(())
    } else {
        Err(Failure::Private)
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
    let next = from.join(location).map_err(|_| Failure::Redirect)?;
    same_origin(from, &next)
        .then_some(Some(next))
        .ok_or(Failure::Redirect)
}

pub fn same_origin(from: &Url, next: &Url) -> bool {
    from.scheme() == next.scheme()
        && from.host() == next.host()
        && from.port_or_known_default() == next.port_or_known_default()
}

/// The answer as JSON, read no further than `most_bytes`.
async fn read(mut response: reqwest::Response, most_bytes: usize) -> Result<Value, Failure> {
    answered(response.status())?;
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| Failure::Unreachable)? {
        body.extend_from_slice(&chunk);
        if body.len() > most_bytes {
            return Err(Failure::Answer);
        }
    }
    serde_json::from_slice(&body).map_err(|_| Failure::Answer)
}

/// A refused key, or any other failure the provider answers with.
fn answered(status: StatusCode) -> Result<(), Failure> {
    match status {
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => Err(Failure::Key),
        status if !status.is_success() => Err(Failure::Status),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests;
