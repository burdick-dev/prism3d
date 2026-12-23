//! Redeeming a ChatGPT sign-in for tokens, checking the ID token it brings, and refreshing them.
//! Every request goes to OpenAI's accounts service, which takes no client secret.

use jsonwebtoken::Validation;
use jsonwebtoken::decode;
use jsonwebtoken::decode_header;
use reqwest::header::HeaderMap;
use serde::Deserialize;
use serde_json::Value;
use url::Url;

use super::sign_in::PLAN_SCOPE;
use super::sign_in::REDIRECT_URI;
use super::sign_in::RESOURCE;
use super::sign_in::Refusal;
use crate::ai::reach::Answer;
use crate::ai::reach::Destination;
use crate::ai::reach::Failure;
use crate::ai::reach::Network;
use crate::ai::reach::Reach;
use crate::ai::reach::Sending;
use crate::ai::reach::answered;
use crate::ai::reach::same_origin;
use crate::sign_in::Jwks;
use crate::sign_in::decoding_key;
use crate::sign_in::select_key;

/// The errors that mean a saved sign-in can no longer be refreshed, and the person signs in again.
const SIGN_IN_AGAIN: [&str; 6] = [
    "invalid_grant",
    "invalid_refresh_token",
    "token_expired",
    "refresh_token_expired",
    "refresh_token_invalidated",
    "refresh_token_reused",
];

/// What OpenAI's token endpoint answers.
#[derive(Debug, Deserialize)]
pub struct Tokens {
    pub access_token: String,
    #[serde(default)]
    pub refresh_token: Option<String>,
    #[serde(default)]
    pub id_token: Option<String>,
    pub expires_in: i64,
    #[serde(default)]
    pub scope: Option<String>,
    /// When they arrived, in seconds since 1970: their lifetime counts from here.
    #[serde(skip, default = "now")]
    pub received: i64,
}

fn now() -> i64 {
    sqlx::types::chrono::Utc::now().timestamp()
}

/// What a finished sign-in redeems.
pub struct Grant<'a> {
    pub client_id: &'a str,
    pub code: &'a str,
    pub verifier: &'a str,
    pub nonce: &'a str,
}

/// The tokens a finished sign-in redeems, once its ID token is checked. A plan that does not let
/// other apps use it is refused here.
pub async fn redeem(reach: &Reach, grant: &Grant<'_>) -> Result<Tokens, SignInFailure> {
    let form = [
        ("grant_type", "authorization_code"),
        ("client_id", grant.client_id),
        ("code", grant.code),
        ("code_verifier", grant.verifier),
        ("redirect_uri", REDIRECT_URI),
        ("resource", RESOURCE),
    ];
    let answer = post(reach, &form).await.map_err(SignInFailure::Reach)?;
    let tokens = issued(&answer).map_err(SignInFailure::Refusal)?;
    plan_shared(&tokens)?;
    let id_token = tokens.id_token.as_deref().ok_or(Refusal::Refused);
    let id_token = id_token.map_err(SignInFailure::Refusal)?;
    checked(reach, id_token, grant).await?;
    Ok(tokens)
}

/// Fresh tokens for a saved sign-in.
pub async fn refresh(reach: &Reach, client_id: &str, refresh: &str) -> Result<Tokens, Failure> {
    let form = [
        ("grant_type", "refresh_token"),
        ("client_id", client_id),
        ("refresh_token", refresh),
        ("resource", RESOURCE),
    ];
    let answer = post(reach, &form).await?;
    match error_code(&answer) {
        None => serde_json::from_value(answer.body).map_err(unreadable),
        Some(code) if SIGN_IN_AGAIN.contains(&code.as_str()) => Err(Failure::SignInAgain),
        Some(_) => Err(Failure::Status),
    }
}

/// Revokes a saved sign-in's refresh token at the revocation endpoint OpenAI's discovery names.
pub async fn revoke(reach: &Reach, client_id: &str, refresh: &str) -> Result<(), Failure> {
    let endpoint = revocation_endpoint(reach).await?;
    let form = [
        ("token", refresh),
        ("token_type_hint", "refresh_token"),
        ("client_id", client_id),
    ];
    let to = Destination {
        url: &endpoint,
        network: Network::Trusted,
    };
    let answer = reach
        .ask(&to, HeaderMap::new(), Sending::Form(&form))
        .await?;
    answered(answer.status)
}

/// The revocation endpoint, only on OpenAI's accounts service itself.
async fn revocation_endpoint(reach: &Reach) -> Result<String, Failure> {
    let auth = reach.endpoints.chatgpt_auth.as_str();
    let url = format!("{auth}/.well-known/openid-configuration");
    let to = Destination {
        url: &url,
        network: Network::Trusted,
    };
    let discovery = reach.get_json(&to, HeaderMap::new()).await?;
    let endpoint = discovery.get("revocation_endpoint").and_then(Value::as_str);
    let endpoint = endpoint.and_then(|endpoint| Url::parse(endpoint).ok());
    let home = Url::parse(auth).map_err(|_not_an_address| Failure::Answer)?;
    endpoint
        .filter(|endpoint| same_origin(&home, endpoint))
        .map(String::from)
        .ok_or(Failure::Answer)
}

/// Why a sign-in did not finish: the address or ChatGPT's answer, or reaching OpenAI.
#[derive(Debug)]
pub enum SignInFailure {
    Refusal(Refusal),
    Reach(Failure),
}

impl From<Refusal> for SignInFailure {
    fn from(refusal: Refusal) -> Self {
        Self::Refusal(refusal)
    }
}

async fn post(reach: &Reach, form: &[(&str, &str)]) -> Result<Answer, Failure> {
    let url = format!("{}/api/accounts/oauth/token", reach.endpoints.chatgpt_auth);
    let to = Destination {
        url: &url,
        network: Network::Trusted,
    };
    reach.ask(&to, HeaderMap::new(), Sending::Form(form)).await
}

/// The error a failed answer names, or none for tokens.
fn error_code(answer: &Answer) -> Option<String> {
    if answer.status.is_success() {
        return None;
    }
    let named = answer.body.get("error").and_then(Value::as_str);
    Some(named.unwrap_or("").to_string())
}

/// The tokens a code redeems; a code that expired or was used already is refused as such.
fn issued(answer: &Answer) -> Result<Tokens, Refusal> {
    match error_code(answer).as_deref() {
        None => serde_json::from_value(answer.body.clone()).map_err(|error| {
            unreadable(error);
            Refusal::Refused
        }),
        Some("invalid_grant") => Err(Refusal::Expired),
        Some(_) => Err(Refusal::Refused),
    }
}

/// A plan that lets other apps use it grants the plan scope.
fn plan_shared(tokens: &Tokens) -> Result<(), SignInFailure> {
    let scope = tokens.scope.as_deref().unwrap_or("");
    let granted = scope.split_whitespace().any(|scope| scope == PLAN_SCOPE);
    granted
        .then_some(())
        .ok_or(SignInFailure::Reach(Failure::PlanNotShared))
}

#[derive(Deserialize)]
struct Claims {
    nonce: Option<String>,
}

/// The ID token is signed by OpenAI, for this server's client id, and for this sign-in.
async fn checked(reach: &Reach, id_token: &str, grant: &Grant<'_>) -> Result<(), SignInFailure> {
    let issuer = reach.endpoints.chatgpt_auth.as_str();
    let header = decode_header(id_token).map_err(unverified)?;
    let jwks = keys(reach, issuer).await.map_err(SignInFailure::Reach)?;
    let key =
        select_key(&jwks, header.kid.as_deref()).and_then(|jwk| decoding_key(&header.alg, jwk));
    let key = key.ok_or(Refusal::Refused)?;
    let mut validation = Validation::new(header.alg);
    validation.set_issuer(&[issuer]);
    validation.set_audience(&[grant.client_id]);
    validation.set_required_spec_claims(&["exp", "iss", "aud"]);
    let claims = decode::<Claims>(id_token, &key, &validation).map_err(unverified)?;
    let same = claims.claims.nonce.as_deref() == Some(grant.nonce);
    Ok(same.then_some(()).ok_or(Refusal::Refused)?)
}

/// OpenAI's answer did not have the expected shape. Only the kind of fault is logged: the answer
/// holds tokens, and the fault's own text can quote them.
fn unreadable(error: serde_json::Error) -> Failure {
    tracing::debug!(fault = ?error.classify(), "OpenAI's sign-in answer could not be read");
    Failure::Answer
}

/// The ID token did not pass its checks. The kind says which check, and holds none of the token.
fn unverified(error: jsonwebtoken::errors::Error) -> Refusal {
    tracing::debug!(kind = ?error.kind(), "a ChatGPT ID token was refused");
    Refusal::Refused
}

async fn keys(reach: &Reach, issuer: &str) -> Result<Jwks, Failure> {
    let url = format!("{issuer}/.well-known/jwks.json");
    let to = Destination {
        url: &url,
        network: Network::Trusted,
    };
    let answer = reach.get_json(&to, HeaderMap::new()).await?;
    serde_json::from_value(answer).map_err(unreadable)
}

#[cfg(test)]
mod tests;
