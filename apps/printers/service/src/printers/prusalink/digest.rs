//! Named PrusaLink connections use HTTP Digest on plain HTTP. Never send their
//! password as a header, even if a challenge is missing. Standalone API-key
//! connections without a Digest username retain their existing firmware support.

use reqwest::Method;
use reqwest::Response;
use reqwest::header::AUTHORIZATION;
use reqwest::header::WWW_AUTHENTICATE;

use crate::printers::protocol::Target;

pub async fn send(
    http: &reqwest::Client,
    method: Method,
    target: Target<'_>,
    path: &str,
) -> Result<Response, ()> {
    let url = format!("{}{path}", target.address);
    let Some(password) = target.secret else {
        return http
            .request(method, url)
            .send()
            .await
            .map_err(|_transport| ());
    };
    // reqwest does not strip X-Api-Key on redirects. Keep both attempts direct.
    let direct = super::direct_client().ok_or(())?;
    let mut request = direct.request(method.clone(), &url);
    if !requires_digest(target) {
        request = request.header("X-Api-Key", password);
    }
    let first = request.send().await.map_err(|_transport| ())?;
    respond(first, method, target, path).await
}

pub(super) fn requires_digest(target: Target<'_>) -> bool {
    target.username.is_some() && !target.address.starts_with("https://")
}

pub(super) async fn respond(
    first: Response,
    method: Method,
    target: Target<'_>,
    path: &str,
) -> Result<Response, ()> {
    if first.status() != reqwest::StatusCode::UNAUTHORIZED {
        return Ok(first);
    }
    let password = target.secret.ok_or(())?;
    let username = target.username.unwrap_or(super::DIGEST_USER);
    let Some(answer) = answer(&first, username, password, &method, path) else {
        return Ok(first);
    };
    super::direct_client()
        .ok_or(())?
        .request(method, format!("{}{path}", target.address))
        .header(AUTHORIZATION, answer)
        .send()
        .await
        .map_err(|_transport| ())
}

fn answer(
    challenge: &Response,
    username: &str,
    password: &str,
    method: &Method,
    path: &str,
) -> Option<String> {
    let header = challenge.headers().get(WWW_AUTHENTICATE)?.to_str().ok()?;
    let mut prompt = digest_auth::parse(header).ok()?;
    let context = digest_auth::AuthContext::new_with_method(
        username,
        password,
        path,
        None::<&[u8]>,
        digest_auth::HttpMethod::from(method.as_str()),
    );
    Some(prompt.respond(&context).ok()?.to_header_string())
}
