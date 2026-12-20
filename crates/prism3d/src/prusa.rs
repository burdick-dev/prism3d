//! Personal Prusa MCP connections, not sign-in to Prism3D. Only the public
//! client registration is shared. Each grant belongs to its initiating profile.

use std::time::{Duration, SystemTime};

use reqwest::{Client, RequestBuilder, StatusCode};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::json;
use tokio::time::Instant;
use url::Url;
use uuid::Uuid;

use crate::sign_in::{code_challenge, public_origin, random_token};

mod discovery;
mod http;
mod registration;
mod store;
#[cfg(test)]
mod tests;

pub(crate) use http::routes;
pub use registration::Connector;

const ISSUER: &str = "https://mcp.prusa3d.com/";
const RESOURCE: &str = "https://mcp.prusa3d.com/mcp";
// Prusa's Bearer challenge for this resource requests both scopes. Pin them
// rather than automatically expanding consent if the service changes.
const SCOPE: &str = "basic_info openid";
const MAX_REPLY: usize = 32 * 1024;
const ATTEMPT_LIFETIME: Duration = Duration::from_secs(600);

/// Never include provider bodies, callback parameters or credentials in errors.
#[derive(Debug, PartialEq, Eq)]
enum Failure {
    InvalidOrigin,
    Registration,
    InvalidCallback,
    Reconnect,
    Rejected,
    Limited,
    Unavailable,
}

#[derive(Clone)]
struct Registration {
    http: Client,
    client_id: String,
    redirect_uri: String,
    issuer: String,
}

struct Pending {
    registration: Registration,
    profile: Uuid,
    state: String,
    verifier: String,
    deadline: Instant,
}

/// An MCP grant is not proof of a Printables identity or access to a printer.
struct Grant {
    registration: Registration,
    profile: Uuid,
    tokens: Tokens,
}

#[derive(Serialize, Deserialize)]
struct Tokens {
    access_token: String,
    refresh_token: Option<String>,
    expires: SystemTime,
}

#[derive(Deserialize)]
struct Registered {
    client_id: String,
    redirect_uris: Vec<String>,
    token_endpoint_auth_method: String,
    client_secret: Option<String>,
}

#[derive(Deserialize)]
struct Issued {
    token_type: String,
    access_token: String,
    refresh_token: Option<String>,
    expires_in: u64,
}

impl Registration {
    fn callback(origin: &str) -> Result<String, Failure> {
        let origin = public_origin(origin).ok_or(Failure::InvalidOrigin)?;
        Ok(format!("{origin}/api/connected-accounts/prusa/callback"))
    }

    fn client() -> Result<Client, Failure> {
        Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .timeout(Duration::from_secs(8))
            .build()
            .map_err(|_| Failure::Unavailable)
    }

    async fn register_at(origin: &str, issuer: &str) -> Result<Self, Failure> {
        let redirect_uri = Self::callback(origin)?;
        let http = Self::client()?;
        let request = http.post(format!("{issuer}register")).json(&json!({
            "client_name": "Prism3D",
            "redirect_uris": [&redirect_uri],
            "token_endpoint_auth_method": "none",
            "grant_types": ["authorization_code", "refresh_token"],
            "response_types": ["code"],
            "scope": SCOPE
        }));
        let app: Registered = send(request).await?;
        if !credential(&app.client_id)
            || app.token_endpoint_auth_method != "none"
            || app.client_secret.is_some()
            || app.redirect_uris != [redirect_uri.as_str()]
        {
            return Err(Failure::Registration);
        }
        Ok(Self {
            http,
            client_id: app.client_id,
            redirect_uri,
            issuer: issuer.into(),
        })
    }

    /// Keep Pending on the server. Only the authorization URL goes to the browser.
    fn begin(&self, profile: Uuid) -> (Url, Pending) {
        let pending = Pending {
            registration: self.clone(),
            profile,
            state: random_token(),
            verifier: random_token(),
            deadline: Instant::now() + ATTEMPT_LIFETIME,
        };
        let mut url = Url::parse(ISSUER).expect("fixed Prusa issuer");
        url.set_path("/authorize");
        url.query_pairs_mut()
            .append_pair("response_type", "code")
            .append_pair("client_id", &self.client_id)
            .append_pair("redirect_uri", &self.redirect_uri)
            .append_pair("resource", RESOURCE)
            .append_pair("scope", SCOPE)
            .append_pair("state", &pending.state)
            .append_pair("code_challenge_method", "S256")
            .append_pair("code_challenge", &code_challenge(&pending.verifier));
        (url, pending)
    }

    async fn token(&self, fields: &[(&str, &str)]) -> Result<Tokens, Failure> {
        let started = SystemTime::now();
        let reply: Issued =
            send(self.http.post(format!("{}token", self.issuer)).form(fields)).await?;
        let expires = started
            .checked_add(Duration::from_secs(reply.expires_in))
            .ok_or(Failure::Unavailable)?;
        if !reply.token_type.eq_ignore_ascii_case("bearer") || expires <= SystemTime::now() {
            return Err(Failure::Unavailable);
        }
        if !credential(&reply.access_token)
            || reply
                .refresh_token
                .as_deref()
                .is_some_and(|s| !credential(s))
        {
            return Err(Failure::Unavailable);
        }
        Ok(Tokens {
            access_token: reply.access_token,
            refresh_token: reply.refresh_token,
            expires,
        })
    }
}

impl Pending {
    /// Consume this attempt even on failure. Prusa advertises RFC 9207 `iss`.
    async fn finish(
        self,
        profile: Uuid,
        state: &str,
        issuer: &str,
        code: &str,
    ) -> Result<Grant, Failure> {
        if profile != self.profile || state != self.state || issuer != ISSUER {
            return Err(Failure::InvalidCallback);
        }
        if Instant::now() >= self.deadline || !credential(code) {
            return Err(Failure::InvalidCallback);
        }
        let app = self.registration;
        let tokens = app
            .token(&[
                ("grant_type", "authorization_code"),
                ("client_id", &app.client_id),
                ("redirect_uri", &app.redirect_uri),
                ("resource", RESOURCE),
                ("code_verifier", &self.verifier),
                ("code", code),
            ])
            .await?;
        Ok(Grant {
            registration: app,
            profile,
            tokens,
        })
    }
}

impl Grant {
    /// Renew on demand, not on a timer. A transient failure must not erase a
    /// working refresh token. A rotated token replaces its predecessor.
    async fn ensure_current(&mut self) -> Result<bool, Failure> {
        if SystemTime::now() < self.tokens.expires {
            return Ok(false);
        }
        let refresh = self
            .tokens
            .refresh_token
            .as_deref()
            .ok_or(Failure::Reconnect)?;
        let result = self
            .registration
            .token(&[
                ("grant_type", "refresh_token"),
                ("client_id", &self.registration.client_id),
                ("resource", RESOURCE),
                ("refresh_token", refresh),
            ])
            .await;
        if matches!(result, Err(Failure::Reconnect)) {
            self.tokens.refresh_token = None;
        }
        let mut tokens = result?;
        if tokens.refresh_token.is_none() {
            tokens.refresh_token = self.tokens.refresh_token.take();
        }
        self.tokens = tokens;
        Ok(true)
    }
}

fn credential(value: &str) -> bool {
    (1..=8192).contains(&value.len()) && value.bytes().all(|byte| byte.is_ascii_graphic())
}

async fn send<T: DeserializeOwned>(request: RequestBuilder) -> Result<T, Failure> {
    let response = request.send().await.map_err(|_| Failure::Unavailable)?;
    let status = response.status();
    match status {
        StatusCode::TOO_MANY_REQUESTS => return Err(Failure::Limited),
        StatusCode::OK
        | StatusCode::CREATED
        | StatusCode::BAD_REQUEST
        | StatusCode::UNAUTHORIZED => {}
        _ => return Err(Failure::Unavailable),
    }
    let bytes = bounded(response, MAX_REPLY).await?;
    #[derive(Deserialize)]
    struct Outcome {
        error: Option<String>,
    }
    let outcome: Outcome = serde_json::from_slice(&bytes).map_err(|_| Failure::Unavailable)?;
    match outcome.error.as_deref() {
        Some("invalid_grant") => Err(Failure::Reconnect),
        Some("invalid_client" | "invalid_redirect_uri" | "invalid_client_metadata") => {
            Err(Failure::Registration)
        }
        None if status.is_success() => {
            serde_json::from_slice(&bytes).map_err(|_| Failure::Unavailable)
        }
        _ => Err(Failure::Unavailable),
    }
}

async fn bounded(mut response: reqwest::Response, limit: usize) -> Result<Vec<u8>, Failure> {
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| Failure::Unavailable)? {
        if bytes.len() + chunk.len() > limit {
            return Err(Failure::Unavailable);
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}
