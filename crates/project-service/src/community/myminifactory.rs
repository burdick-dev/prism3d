//! MyMiniFactory's confidential-client code flow. Only the browser visits
//! /web/authorize; Projects never needs an account identifier or refresh token.

use std::time::{Duration, UNIX_EPOCH};

use serde::{Deserialize, de::DeserializeOwned};
use url::Url;

#[cfg(test)]
mod tests;

const AUTH: &str = "https://auth.myminifactory.com";
const MAX_CREDENTIAL: usize = 4096;
const MAX_REPLY: usize = 16 * 1024;
// Reject millisecond timestamps instead of accepting a grant beyond year 9999.
const MAX_UNIX_SECONDS: i64 = 253_402_300_799;

#[derive(Clone)]
pub(super) struct Client {
    http: reqwest::Client,
    base: String,
    client_id: String,
    secret: String,
    redirect_uri: String,
}

pub(super) struct Grant {
    pub token: String,
    pub expires_at: i64,
}

#[derive(Debug, Eq, PartialEq)]
pub(super) enum Failure {
    Invalid,
    Limited,
    Unavailable,
}

#[derive(Deserialize)]
struct Issued {
    access_token: String,
    token_type: String,
    expires_in: i64,
}

#[derive(Deserialize)]
struct Introspection {
    active: bool,
    // Inactive tokens can have only the active flag.
    client_id: Option<String>,
    token_type: Option<String>,
    exp: Option<i64>,
}

#[derive(Deserialize)]
struct Outcome {
    error: Option<String>,
}

impl Client {
    pub(super) fn new(
        client_id: String,
        secret: String,
        redirect_uri: String,
    ) -> Result<Self, reqwest::Error> {
        Ok(Self {
            http: reqwest::Client::builder()
                .no_proxy()
                .redirect(reqwest::redirect::Policy::none())
                .retry(reqwest::retry::never())
                .timeout(Duration::from_secs(8))
                .build()?,
            base: AUTH.into(),
            client_id,
            secret,
            redirect_uri,
        })
    }

    #[cfg(test)]
    pub(super) fn fixture(
        base: &str,
        client_id: String,
        secret: String,
        redirect_uri: String,
    ) -> Self {
        Self {
            base: base.into(),
            ..Self::new(client_id, secret, redirect_uri).unwrap()
        }
    }

    pub(super) fn authorization_url(&self, state: &str) -> String {
        let mut url = Url::parse(AUTH).expect("fixed MyMiniFactory URL");
        url.set_path("/web/authorize");
        url.query_pairs_mut()
            .append_pair("client_id", &self.client_id)
            .append_pair("redirect_uri", &self.redirect_uri)
            .append_pair("response_type", "code")
            .append_pair("scope", "basic")
            .append_pair("state", state);
        url.into()
    }

    pub(super) async fn exchange(&self, code: &str) -> Result<Grant, Failure> {
        validate_credential(code)?;
        let started = now()?;
        let issued: Issued = self
            .post(
                "/v1/oauth/tokens",
                &[
                    ("grant_type", "authorization_code"),
                    ("code", code),
                    ("redirect_uri", &self.redirect_uri),
                ],
            )
            .await?;
        if !issued.token_type.eq_ignore_ascii_case("Bearer") || issued.expires_in <= 0 {
            return Err(Failure::Invalid);
        }
        let expires_at = started
            .checked_add(issued.expires_in)
            .ok_or(Failure::Unavailable)?;
        let verified = self.check(&issued.access_token).await?;
        Ok(Grant {
            token: issued.access_token,
            expires_at: unexpired(expires_at.min(verified))?,
        })
    }

    pub(super) async fn check(&self, token: &str) -> Result<i64, Failure> {
        validate_credential(token)?;
        let reply: Introspection = self
            .post(
                "/v1/oauth/introspect",
                &[("token", token), ("token_type_hint", "access_token")],
            )
            .await?;
        if !reply.active {
            return Err(Failure::Invalid);
        }
        let app = reply.client_id.ok_or(Failure::Unavailable)?;
        let kind = reply.token_type.ok_or(Failure::Unavailable)?;
        if app != self.client_id || !kind.eq_ignore_ascii_case("Bearer") {
            return Err(Failure::Invalid);
        }
        unexpired(reply.exp.ok_or(Failure::Unavailable)?)
    }

    async fn post<T: DeserializeOwned>(
        &self,
        path: &'static str,
        form: &[(&str, &str)],
    ) -> Result<T, Failure> {
        let response = self
            .http
            .post(format!("{}{path}", self.base))
            .basic_auth(&self.client_id, Some(&self.secret))
            .form(form)
            .send()
            .await
            .map_err(|_transport_error| Failure::Unavailable)?;
        let status = response.status().as_u16();
        match status {
            200 | 400 | 401 | 403 => decode(status, &bounded_body(response).await?),
            429 => Err(Failure::Limited),
            _ => Err(Failure::Unavailable),
        }
    }
}

async fn bounded_body(mut response: reqwest::Response) -> Result<Vec<u8>, Failure> {
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_transport_error| Failure::Unavailable)?
    {
        if bytes.len() + chunk.len() > MAX_REPLY {
            return Err(Failure::Unavailable);
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

// A 401 alone can mean our app credentials failed, not the person's grant.
// Read only the OAuth outcome before decoding any success fields.
fn decode<T: DeserializeOwned>(status: u16, body: &[u8]) -> Result<T, Failure> {
    let outcome: Outcome =
        serde_json::from_slice(body).map_err(|_malformed_reply| Failure::Unavailable)?;
    match outcome.error.as_deref() {
        Some("invalid_grant" | "invalid_token") => Err(Failure::Invalid),
        None if status == 200 => {
            serde_json::from_slice(body).map_err(|_malformed_reply| Failure::Unavailable)
        }
        _ => Err(Failure::Unavailable),
    }
}

fn validate_credential(value: &str) -> Result<(), Failure> {
    if !(1..=MAX_CREDENTIAL).contains(&value.len()) || !value.bytes().all(|c| c.is_ascii_graphic())
    {
        return Err(Failure::Invalid);
    }
    Ok(())
}

fn unexpired(expiry: i64) -> Result<i64, Failure> {
    if expiry > MAX_UNIX_SECONDS {
        return Err(Failure::Unavailable);
    }
    if expiry <= now()? {
        return Err(Failure::Invalid);
    }
    Ok(expiry)
}

fn now() -> Result<i64, Failure> {
    let elapsed = UNIX_EPOCH
        .elapsed()
        .map_err(|_clock_before_epoch| Failure::Unavailable)?;
    i64::try_from(elapsed.as_secs()).map_err(|_overflow| Failure::Unavailable)
}
