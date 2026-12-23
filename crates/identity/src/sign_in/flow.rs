use jsonwebtoken::Validation;
use jsonwebtoken::decode;
use jsonwebtoken::decode_header;
use serde::Deserialize;

use super::cookie::code_challenge;
use super::jwks::Jwks;
use super::jwks::decoding_key;
use super::jwks::select_key;
use super::provider::Provider;
use super::provider::acceptable_url;

#[derive(Debug)]
pub enum SignInError {
    Discovery,
    Token,
    Keys,
    Rejected,
}

#[derive(Debug)]
pub struct Identity {
    pub subject: String,
}

pub async fn authorize_redirect(
    http: &reqwest::Client,
    provider: &Provider,
    redirect_uri: &str,
    state: &str,
    nonce: &str,
    verifier: &str,
) -> Result<String, SignInError> {
    let (authorize, scope) = match provider.protocol.as_str() {
        "oidc" => {
            let issuer = provider
                .issuer_url
                .as_deref()
                .ok_or(SignInError::Discovery)?;
            let discovery = discovery(http, issuer).await?;
            (
                discovery.authorization_endpoint,
                Some(
                    provider
                        .scope
                        .clone()
                        .unwrap_or_else(|| "openid".to_string()),
                ),
            )
        }
        "oauth2" => (
            provider
                .authorize_url
                .clone()
                .ok_or(SignInError::Discovery)?,
            provider.scope.clone(),
        ),
        _ => return Err(SignInError::Rejected),
    };
    if !acceptable_url(&authorize) {
        return Err(SignInError::Discovery);
    }
    let mut pairs = vec![
        ("response_type", "code".to_string()),
        ("client_id", provider.client_id.clone()),
        ("redirect_uri", redirect_uri.to_string()),
        ("state", state.to_string()),
        ("nonce", nonce.to_string()),
        ("code_challenge", code_challenge(verifier)),
        ("code_challenge_method", "S256".to_string()),
    ];
    if let Some(scope) = scope {
        pairs.push(("scope", scope));
    }
    if provider.response_mode == "form_post" {
        pairs.push(("response_mode", "form_post".to_string()));
    }
    Ok(with_query(&authorize, &pairs))
}

/// What the callback brings back to redeem for tokens.
pub struct Grant<'a> {
    pub redirect_uri: &'a str,
    pub code: &'a str,
    pub verifier: &'a str,
}

pub async fn exchange(
    http: &reqwest::Client,
    provider: &Provider,
    grant: &Grant<'_>,
    nonce: &str,
) -> Result<Identity, SignInError> {
    let identity = match provider.protocol.as_str() {
        "oidc" => {
            let issuer = provider
                .issuer_url
                .as_deref()
                .ok_or(SignInError::Discovery)?;
            exchange_oidc(http, provider, issuer, grant, nonce).await
        }
        "oauth2" => exchange_oauth(http, provider, grant).await,
        _ => Err(SignInError::Rejected),
    };
    if let Err(error) = &identity {
        tracing::warn!(?error, provider = %provider.name, "sign-in failed");
    }
    identity
}

async fn exchange_oidc(
    http: &reqwest::Client,
    provider: &Provider,
    issuer: &str,
    grant: &Grant<'_>,
    nonce: &str,
) -> Result<Identity, SignInError> {
    let discovery = discovery(http, issuer).await?;
    if trim_slash(&discovery.issuer) != trim_slash(issuer)
        || !acceptable_url(&discovery.token_endpoint)
        || !acceptable_url(&discovery.jwks_uri)
    {
        return Err(SignInError::Discovery);
    }
    let token = token_response(
        http,
        &discovery.token_endpoint,
        provider,
        grant,
        use_basic(&discovery.token_endpoint_auth_methods_supported),
    )
    .await?;
    let id_token = token.id_token.ok_or(SignInError::Token)?;
    let header = decode_header(&id_token).map_err(unverified)?;
    let jwks: Jwks = http
        .get(&discovery.jwks_uri)
        .send()
        .await
        .map_err(unanswered(SignInError::Keys))?
        .error_for_status()
        .map_err(unanswered(SignInError::Keys))?
        .json()
        .await
        .map_err(unanswered(SignInError::Keys))?;
    let jwk = select_key(&jwks, header.kid.as_deref()).ok_or(SignInError::Keys)?;
    let key = decoding_key(&header.alg, jwk).ok_or(SignInError::Keys)?;
    let mut validation = Validation::new(header.alg);
    validation.set_issuer(&[discovery.issuer.as_str()]);
    validation.set_audience(&[provider.client_id.as_str()]);
    validation.required_spec_claims.extend([
        "exp".to_string(),
        "iss".to_string(),
        "aud".to_string(),
    ]);
    let data = decode::<IdClaims>(&id_token, &key, &validation).map_err(unverified)?;
    if data.claims.nonce.as_deref() != Some(nonce) {
        return Err(SignInError::Rejected);
    }
    Ok(Identity {
        subject: data.claims.sub,
    })
}

async fn exchange_oauth(
    http: &reqwest::Client,
    provider: &Provider,
    grant: &Grant<'_>,
) -> Result<Identity, SignInError> {
    let token_url = provider
        .token_url
        .as_deref()
        .ok_or(SignInError::Discovery)?;
    let user_url = provider.user_url.as_deref().ok_or(SignInError::Discovery)?;
    if !acceptable_url(token_url) || !acceptable_url(user_url) {
        return Err(SignInError::Discovery);
    }
    let token = token_response(http, token_url, provider, grant, false).await?;
    let access_token = token.access_token.ok_or(SignInError::Token)?;
    let user: UserInfo = http
        .get(user_url)
        .bearer_auth(&access_token)
        .header("accept", "application/json")
        .header("user-agent", "prism3d")
        .send()
        .await
        .map_err(unanswered(SignInError::Token))?
        .error_for_status()
        .map_err(unanswered(SignInError::Token))?
        .json()
        .await
        .map_err(unanswered(SignInError::Rejected))?;
    let subject = user
        .sub
        .or_else(|| match user.id {
            Some(serde_json::Value::String(value)) => Some(value),
            Some(serde_json::Value::Number(value)) => Some(value.to_string()),
            _ => None,
        })
        .ok_or(SignInError::Rejected)?;
    Ok(Identity { subject })
}

async fn token_response(
    http: &reqwest::Client,
    url: &str,
    provider: &Provider,
    grant: &Grant<'_>,
    basic: bool,
) -> Result<TokenResponse, SignInError> {
    let Grant {
        redirect_uri,
        code,
        verifier,
    } = *grant;
    let mut request = http.post(url).header("accept", "application/json");
    if basic {
        request = request.basic_auth(&provider.client_id, Some(&provider.client_secret));
        request = request.form(&[
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", redirect_uri),
            ("code_verifier", verifier),
        ]);
    } else {
        request = request.form(&[
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", redirect_uri),
            ("client_id", provider.client_id.as_str()),
            ("client_secret", provider.client_secret.as_str()),
            ("code_verifier", verifier),
        ]);
    }
    request
        .send()
        .await
        .map_err(unanswered(SignInError::Token))?
        .error_for_status()
        .map_err(unanswered(SignInError::Token))?
        .json()
        .await
        .map_err(unanswered(SignInError::Token))
}

/// For `map_err`: the provider did not answer a request, or not with what was asked for. Why goes
/// to the log without the address; the sign-in fails as `failure`.
fn unanswered(failure: SignInError) -> impl FnOnce(reqwest::Error) -> SignInError {
    move |error| {
        tracing::debug!(error = %error.without_url(), "a sign-in provider request failed");
        failure
    }
}

/// The ID token did not pass its checks.
fn unverified(error: jsonwebtoken::errors::Error) -> SignInError {
    super::log_id_token_refusal(&error, "an ID token was refused");
    SignInError::Rejected
}

#[cfg(test)]
#[test]
fn an_unreadable_id_token_does_not_sign_the_person_in() {
    let error = decode_header("not a token").unwrap_err();
    assert!(matches!(unverified(error), SignInError::Rejected));
}

fn use_basic(methods: &Option<Vec<String>>) -> bool {
    !matches!(
        methods,
        Some(methods)
            if methods.iter().any(|method| method == "client_secret_post")
                && !methods.iter().any(|method| method == "client_secret_basic")
    )
}

async fn discovery(http: &reqwest::Client, issuer: &str) -> Result<Discovery, SignInError> {
    let url = format!(
        "{}/.well-known/openid-configuration",
        issuer.trim_end_matches('/')
    );
    http.get(url)
        .send()
        .await
        .map_err(unanswered(SignInError::Discovery))?
        .error_for_status()
        .map_err(unanswered(SignInError::Discovery))?
        .json()
        .await
        .map_err(unanswered(SignInError::Discovery))
}

fn with_query(base: &str, pairs: &[(&str, String)]) -> String {
    let mut url = String::from(base);
    url.push(if base.contains('?') { '&' } else { '?' });
    for (index, (name, value)) in pairs.iter().enumerate() {
        if index > 0 {
            url.push('&');
        }
        url.push_str(name);
        url.push('=');
        url.push_str(&urlencoding::encode(value));
    }
    url
}

fn trim_slash(value: &str) -> &str {
    value.trim_end_matches('/')
}

#[derive(Deserialize)]
struct Discovery {
    issuer: String,
    authorization_endpoint: String,
    token_endpoint: String,
    jwks_uri: String,
    #[serde(default)]
    token_endpoint_auth_methods_supported: Option<Vec<String>>,
}

#[derive(Deserialize)]
struct TokenResponse {
    id_token: Option<String>,
    access_token: Option<String>,
}

#[derive(Deserialize)]
struct IdClaims {
    sub: String,
    nonce: Option<String>,
}

#[derive(Deserialize)]
struct UserInfo {
    sub: Option<String>,
    id: Option<serde_json::Value>,
}
