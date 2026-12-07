//! PrusaLink signs requests with HTTP Digest. A request goes out unsigned; when the printer
//! answers 401 with a Digest challenge, it is sent again with the answer to that challenge.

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
) -> Result<Response, reqwest::Error> {
    let url = format!("{}{path}", target.address);
    let first = http.request(method.clone(), &url).send().await?;
    if first.status() != reqwest::StatusCode::UNAUTHORIZED {
        return Ok(first);
    }
    let (Some(username), Some(password)) = (target.username, target.secret) else {
        return Ok(first);
    };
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
