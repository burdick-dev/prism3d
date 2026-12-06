use jsonwebtoken::Algorithm;
use jsonwebtoken::DecodingKey;
use jsonwebtoken::Validation;
use jsonwebtoken::decode;
use jsonwebtoken::decode_header;
use serde::Deserialize;

use super::cookie::code_challenge;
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
    pub name: String,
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
                        .unwrap_or_else(|| "openid profile email".to_string()),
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

pub async fn exchange(
    http: &reqwest::Client,
    provider: &Provider,
    redirect_uri: &str,
    code: &str,
    verifier: &str,
    nonce: &str,
) -> Result<Identity, SignInError> {
    let identity = match provider.protocol.as_str() {
        "oidc" => {
            let issuer = provider
                .issuer_url
                .as_deref()
                .ok_or(SignInError::Discovery)?;
            exchange_oidc(http, provider, issuer, redirect_uri, code, verifier, nonce).await
        }
        "oauth2" => exchange_oauth(http, provider, redirect_uri, code, verifier).await,
        _ => Err(SignInError::Rejected),
    };
    if let Err(error) = &identity {
        eprintln!("sign-in failed: {error:?}");
    }
    identity
}

async fn exchange_oidc(
    http: &reqwest::Client,
    provider: &Provider,
    issuer: &str,
    redirect_uri: &str,
    code: &str,
    verifier: &str,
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
        redirect_uri,
        code,
        verifier,
        use_basic(&discovery.token_endpoint_auth_methods_supported),
    )
    .await?;
    let id_token = token.id_token.ok_or(SignInError::Token)?;
    let header = decode_header(&id_token).map_err(|_| SignInError::Rejected)?;
    let jwks: Jwks = http
        .get(&discovery.jwks_uri)
        .send()
        .await
        .map_err(|_| SignInError::Keys)?
        .error_for_status()
        .map_err(|_| SignInError::Keys)?
        .json()
        .await
        .map_err(|_| SignInError::Keys)?;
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
    let data =
        decode::<IdClaims>(&id_token, &key, &validation).map_err(|_| SignInError::Rejected)?;
    if data.claims.nonce.as_deref() != Some(nonce) {
        return Err(SignInError::Rejected);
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
) -> Result<Identity, SignInError> {
    let token_url = provider
        .token_url
        .as_deref()
        .ok_or(SignInError::Discovery)?;
    let user_url = provider.user_url.as_deref().ok_or(SignInError::Discovery)?;
    if !acceptable_url(token_url) || !acceptable_url(user_url) {
        return Err(SignInError::Discovery);
    }
    let token = token_response(
        http,
        token_url,
        provider,
        redirect_uri,
        code,
        verifier,
        false,
    )
    .await?;
    let access_token = token.access_token.ok_or(SignInError::Token)?;
    let user: UserInfo = http
        .get(user_url)
        .bearer_auth(&access_token)
        .header("accept", "application/json")
        .header("user-agent", "prism3d")
        .send()
        .await
        .map_err(|_| SignInError::Token)?
        .error_for_status()
        .map_err(|_| SignInError::Token)?
        .json()
        .await
        .map_err(|_| SignInError::Rejected)?;
    let subject = user
        .sub
        .or_else(|| match user.id {
            Some(serde_json::Value::String(value)) => Some(value),
            Some(serde_json::Value::Number(value)) => Some(value.to_string()),
            _ => None,
        })
        .ok_or(SignInError::Rejected)?;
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
    basic: bool,
) -> Result<TokenResponse, SignInError> {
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
        .map_err(|_| SignInError::Token)?
        .error_for_status()
        .map_err(|_| SignInError::Token)?
        .json()
        .await
        .map_err(|_| SignInError::Token)
}

fn use_basic(methods: &Option<Vec<String>>) -> bool {
    !matches!(
        methods,
        Some(methods)
            if methods.iter().any(|method| method == "client_secret_post")
                && !methods.iter().any(|method| method == "client_secret_basic")
    )
}

fn decoding_key(alg: &Algorithm, jwk: &Jwk) -> Option<DecodingKey> {
    match alg {
        Algorithm::RS256 => {
            let (n, e) = (jwk.n.as_deref()?, jwk.e.as_deref()?);
            DecodingKey::from_rsa_components(n, e).ok()
        }
        Algorithm::ES256 if jwk.crv.as_deref() == Some("P-256") => {
            let (x, y) = (jwk.x.as_deref()?, jwk.y.as_deref()?);
            DecodingKey::from_ec_components(x, y).ok()
        }
        _ => None,
    }
}

async fn discovery(http: &reqwest::Client, issuer: &str) -> Result<Discovery, SignInError> {
    let url = format!(
        "{}/.well-known/openid-configuration",
        issuer.trim_end_matches('/')
    );
    http.get(url)
        .send()
        .await
        .map_err(|_| SignInError::Discovery)?
        .error_for_status()
        .map_err(|_| SignInError::Discovery)?
        .json()
        .await
        .map_err(|_| SignInError::Discovery)
}

fn select_key<'a>(jwks: &'a Jwks, kid: Option<&str>) -> Option<&'a Jwk> {
    if let Some(kid) = kid
        && let Some(key) = jwks.keys.iter().find(|key| key.kid.as_deref() == Some(kid))
    {
        return Some(key);
    }
    if jwks.keys.len() == 1 {
        jwks.keys.first()
    } else {
        None
    }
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
struct Jwks {
    keys: Vec<Jwk>,
}

#[derive(Deserialize)]
struct Jwk {
    kid: Option<String>,
    n: Option<String>,
    e: Option<String>,
    x: Option<String>,
    y: Option<String>,
    crv: Option<String>,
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
