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
) -> Result<Response, ()> {
    let url = format!("{}{path}", target.address);
    let Some(password) = target.secret else {
        return http.request(method, url).send().await.map_err(|_| ());
    };
    // reqwest does not strip X-Api-Key on redirects. Keep both attempts direct.
    let direct = super::direct_client().ok_or(())?;
    let first = direct
        .request(method.clone(), &url)
        .header("X-Api-Key", password)
        .send()
        .await
        .map_err(|_| ())?;
    if first.status() != reqwest::StatusCode::UNAUTHORIZED {
        return Ok(first);
    }
    let username = target.username.unwrap_or(DIGEST_USER);
    let Some(answer) = answer(&first, username, password, &method, path) else {
        return Ok(first);
    };
    direct
        .request(method, &url)
        .header(AUTHORIZATION, answer)
        .send()
        .await
        .map_err(|_| ())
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
