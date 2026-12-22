//! An explicitly configured camera serving one JPEG per GET. Pin its address
//! for the lifetime of the shared feed, including any new TCP connections.

use std::net::IpAddr;
use std::time::Duration;

use bytes::Bytes;
use reqwest::{RequestBuilder, Response, StatusCode, header};
use tokio::time::{Instant, sleep_until, timeout};
use url::Url;

use super::pieces::{Feed, Keep, Piece};
use super::still::Still;
use super::{Failure, WAIT, credentials, pinned_http};

const PERIOD: Duration = Duration::from_secs(1);
const MAX_BYTES: usize = 8 * 1024 * 1024;

pub(in crate::printers) fn allowed(url: &Url) -> bool {
    matches!(url.scheme(), "http" | "https") && super::target::allowed(url)
}

pub(super) async fn poll(url: &Url, peer: IpAddr, feed: &Feed) -> Failure {
    let (bare, user) = credentials(url);
    let Some(client) = pinned_http(&bare, peer) else {
        return Failure::Unsupported;
    };
    let Ok(http) = client.retry(reqwest::retry::never()).build() else {
        return Failure::Unreachable;
    };
    loop {
        let started = Instant::now();
        let next = started + PERIOD;
        let mut request = http.get(bare.clone()).header(header::ACCEPT, "image/jpeg");
        if let Some((name, password)) = &user {
            request = request.basic_auth(name, Some(password));
        }
        let bytes = match timeout(WAIT, frame(request)).await {
            Ok(Ok(bytes)) => bytes,
            Ok(Err(failure)) => return failure,
            Err(_) => return Failure::Unreachable,
        };
        feed.keep_since(started, Still::Jpeg(bytes.clone()));
        feed.send(Piece::Frame { bytes, key: true }, Keep::After(0));
        // A slow camera cannot accumulate ticks or overlap another request.
        sleep_until(next).await;
    }
}

async fn frame(request: RequestBuilder) -> Result<Bytes, Failure> {
    let mut response = request
        .send()
        .await
        .map_err(|_transport| Failure::Unreachable)?;
    if response.status() != StatusCode::OK {
        return Err(Failure::Unreachable);
    }
    if !jpeg_type(&response)
        || response
            .content_length()
            .is_some_and(|n| n > MAX_BYTES as u64)
    {
        return Err(Failure::Unsupported);
    }
    let mut body = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_transport| Failure::Unreachable)?
    {
        if chunk.len() > MAX_BYTES - body.len() {
            return Err(Failure::Unsupported);
        }
        body.extend_from_slice(&chunk);
    }
    tokio::task::spawn_blocking(move || crate::jpeg::sanitize(body))
        .await
        .ok()
        .flatten()
        .filter(|bytes| bytes.len() <= MAX_BYTES)
        .map(Bytes::from)
        .ok_or(Failure::Unsupported)
}

fn jpeg_type(response: &Response) -> bool {
    let mut types = response.headers().get_all(header::CONTENT_TYPE).iter();
    let mime = types
        .next()
        .and_then(|t| t.to_str().ok())
        .and_then(|t| t.split(';').next());
    types.next().is_none() && mime.is_some_and(|t| t.trim().eq_ignore_ascii_case("image/jpeg"))
}

#[cfg(test)]
mod tests;
