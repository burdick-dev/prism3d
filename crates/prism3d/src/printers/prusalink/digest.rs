//! PrusaLink takes one secret, its API key. A request carries it as `X-Api-Key`. Firmware that
//! wants HTTP Digest instead answers 401 with a challenge; the request is then sent again,
//! signed with that same secret as the password of PrusaLink's `maker` user.

use reqwest::Method;
use reqwest::Response;
use reqwest::header::AUTHORIZATION;
use reqwest::header::WWW_AUTHENTICATE;

use crate::printers::protocol::Target;

/// The user PrusaLink signs in as with Digest; Prusa printers show its password as the API key.
const DIGEST_USER: &str = "maker";

pub async fn send(
    http: &reqwest::Client,
    method: Method,
    target: Target<'_>,
    path: &str,
) -> Result<Response, reqwest::Error> {
    let url = format!("{}{path}", target.address);
    let mut request = http.request(method.clone(), &url);
    if let Some(key) = target.secret {
        request = request.header("X-Api-Key", key);
    }
    let first = request.send().await?;
    if first.status() != reqwest::StatusCode::UNAUTHORIZED {
        return Ok(first);
    }
    let Some(password) = target.secret else {
        return Ok(first);
    };
    let username = target.username.unwrap_or(DIGEST_USER);
    let Some(answer) = answer(&first, username, password, &method, path) else {
        return Ok(first);
    };
    http.request(method, &url)
        .header(AUTHORIZATION, answer)
        .send()
        .await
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
