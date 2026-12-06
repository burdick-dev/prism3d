use jsonwebtoken::Algorithm;
use jsonwebtoken::DecodingKey;
use jsonwebtoken::Validation;
use jsonwebtoken::decode;
use jsonwebtoken::decode_header;
use serde::Deserialize;

use super::cookie::code_challenge;
use super::provider::Provider;

#[derive(Debug)]
pub struct Identity {
    pub subject: String,
    pub name: String,
}

pub async fn authorize_redirect(
    http: &reqwest::Client,
    provider: &Provider,
    redirect_uri: &str,
    state: &str,
    nonce: &str,
    verifier: &str,
) -> Result<String, ()> {
    let (authorize, scope) = match provider.protocol.as_str() {
        "oidc" => {
            let issuer = provider.issuer_url.as_deref().ok_or(())?;
            let discovery = discovery(http, issuer).await?;
            (
                discovery.authorization_endpoint,
                provider
                    .scope
                    .clone()
                    .unwrap_or_else(|| "openid profile email".to_string()),
            )
        }
        "oauth2" => (
            provider.authorize_url.clone().ok_or(())?,
            provider
                .scope
                .clone()
                .unwrap_or_else(|| "read:user".to_string()),
        ),
        _ => return Err(()),
    };
    let mut pairs = vec![
        ("response_type", "code".to_string()),
        ("client_id", provider.client_id.clone()),
        ("redirect_uri", redirect_uri.to_string()),
        ("scope", scope),
        ("state", state.to_string()),
        ("nonce", nonce.to_string()),
        ("code_challenge", code_challenge(verifier)),
        ("code_challenge_method", "S256".to_string()),
    ];
    if provider.response_mode == "form_post" {
        pairs.push(("response_mode", "form_post".to_string()));
    }
    Ok(with_query(&authorize, &pairs))
}

pub async fn exchange(
    http: &reqwest::Client,
    provider: &Provider,
    redirect_uri: &str,
    code: &str,
    verifier: &str,
    nonce: &str,
) -> Result<Identity, ()> {
    match provider.protocol.as_str() {
        "oidc" => {
            let issuer = provider.issuer_url.as_deref().ok_or(())?;
            exchange_oidc(http, provider, issuer, redirect_uri, code, verifier, nonce).await
        }
        "oauth2" => exchange_oauth(http, provider, redirect_uri, code, verifier).await,
        _ => Err(()),
    }
}

async fn exchange_oidc(
    http: &reqwest::Client,
    provider: &Provider,
    issuer: &str,
    redirect_uri: &str,
    code: &str,
    verifier: &str,
    nonce: &str,
) -> Result<Identity, ()> {
    let discovery = discovery(http, issuer).await?;
    if trim_slash(&discovery.issuer) != trim_slash(issuer) {
        return Err(());
    }
    let token = token_response(
        http,
        &discovery.token_endpoint,
        provider,
        redirect_uri,
        code,
        verifier,
    )
    .await?;
    let id_token = token.id_token.ok_or(())?;
    let header = decode_header(&id_token).map_err(|_| ())?;
    let jwks: Jwks = http
        .get(&discovery.jwks_uri)
        .send()
        .await
        .map_err(|_| ())?
        .error_for_status()
        .map_err(|_| ())?
        .json()
        .await
        .map_err(|_| ())?;
    let jwk = select_key(&jwks, header.kid.as_deref()).ok_or(())?;
    let (n, e) = (jwk.n.as_deref().ok_or(())?, jwk.e.as_deref().ok_or(())?);
    let mut validation = Validation::new(Algorithm::RS256);
    validation.set_issuer(&[discovery.issuer.as_str()]);
    validation.set_audience(&[provider.client_id.as_str()]);
    let data = decode::<IdClaims>(
        &id_token,
        &DecodingKey::from_rsa_components(n, e).map_err(|_| ())?,
        &validation,
    )
    .map_err(|_| ())?;
    if data.claims.nonce.as_deref() != Some(nonce) {
        return Err(());
    }
    let name = data
        .claims
        .name
        .or(data.claims.email)
        .unwrap_or_else(|| data.claims.sub.clone());
    Ok(Identity {
        subject: data.claims.sub,
        name,
    })
}

async fn exchange_oauth(
    http: &reqwest::Client,
    provider: &Provider,
    redirect_uri: &str,
    code: &str,
    verifier: &str,
) -> Result<Identity, ()> {
    let token_url = provider.token_url.as_deref().ok_or(())?;
    let user_url = provider.user_url.as_deref().ok_or(())?;
    let token = token_response(http, token_url, provider, redirect_uri, code, verifier).await?;
    let access_token = token.access_token.ok_or(())?;
    let user: UserInfo = http
        .get(user_url)
        .bearer_auth(&access_token)
        .header("accept", "application/json")
        .header("user-agent", "prism3d")
        .send()
        .await
        .map_err(|_| ())?
        .error_for_status()
        .map_err(|_| ())?
        .json()
        .await
        .map_err(|_| ())?;
    let subject = user
        .sub
        .or_else(|| match user.id {
            Some(serde_json::Value::String(value)) => Some(value),
            Some(serde_json::Value::Number(value)) => Some(value.to_string()),
            _ => None,
        })
        .ok_or(())?;
    let name = user.name.or(user.login).unwrap_or_else(|| subject.clone());
    Ok(Identity { subject, name })
}

async fn token_response(
    http: &reqwest::Client,
    url: &str,
    provider: &Provider,
    redirect_uri: &str,
    code: &str,
    verifier: &str,
) -> Result<TokenResponse, ()> {
    http.post(url)
        .header("accept", "application/json")
        .form(&[
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", redirect_uri),
            ("client_id", provider.client_id.as_str()),
            ("client_secret", provider.client_secret.as_str()),
            ("code_verifier", verifier),
        ])
        .send()
        .await
        .map_err(|_| ())?
        .error_for_status()
        .map_err(|_| ())?
        .json()
        .await
        .map_err(|_| ())
}

async fn discovery(http: &reqwest::Client, issuer: &str) -> Result<Discovery, ()> {
    let url = format!(
        "{}/.well-known/openid-configuration",
        issuer.trim_end_matches('/')
    );
    http.get(url)
        .send()
        .await
        .map_err(|_| ())?
        .error_for_status()
        .map_err(|_| ())?
        .json()
        .await
        .map_err(|_| ())
}

fn select_key<'a>(jwks: &'a Jwks, kid: Option<&str>) -> Option<&'a Jwk> {
    if let Some(kid) = kid
        && let Some(key) = jwks.keys.iter().find(|key| key.kid.as_deref() == Some(kid))
    {
        return Some(key);
    }
    if jwks.keys.len() == 1 {
        return jwks.keys.first();
    }
    None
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
}

#[derive(Deserialize)]
struct TokenResponse {
    id_token: Option<String>,
    access_token: Option<String>,
}

#[derive(Deserialize)]
struct Jwks {
    keys: Vec<Jwk>,
}

#[derive(Deserialize)]
struct Jwk {
    kid: Option<String>,
    n: Option<String>,
    e: Option<String>,
}

#[derive(Deserialize)]
struct IdClaims {
    sub: String,
    nonce: Option<String>,
    name: Option<String>,
    email: Option<String>,
}

#[derive(Deserialize)]
struct UserInfo {
    sub: Option<String>,
    id: Option<serde_json::Value>,
    name: Option<String>,
    login: Option<String>,
}
