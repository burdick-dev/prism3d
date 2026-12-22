//! Server-side, non-trickle signaling only. The caller supplies SDP from
//! its own receiver. Neither the browser nor the printer API participates.

mod description;
mod peer;
mod resource;
#[cfg(test)]
mod tests;
mod transport;

use std::net::IpAddr;
use std::time::Duration;

use reqwest::{Client, StatusCode, header};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use url::Url;

use super::{Entry, MAX_URL, Printer, camera};
use description::RemoteSdp;
use resource::Resource;

const JSON: &str = "application/json";
const SDP: &str = "application/sdp";
const MAX_BODY: usize = 64 * 1024;
// Upstream camera-streamer limits the entire JSON request, not just the SDP.
const MAX_JSON_REQUEST: usize = 10 * 1024;
const POST_TIMEOUT: Duration = Duration::from_secs(5);

/// Never put a URL, session ID, SDP or response body in an error.
#[derive(Debug, PartialEq, Eq)]
enum Error {
    Unavailable,
    Invalid,
}

/// Persist the validated endpoint, not the transient client or any SDP.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(in crate::printers) enum Endpoint {
    CameraStreamer(String),
    Whep(String),
}

impl Endpoint {
    fn open(&self, peer: IpAddr) -> Option<Signaling> {
        let target = |text: &str| Target::new(Url::parse(text).ok()?, peer);
        match self {
            Self::CameraStreamer(text) => {
                Some(Signaling::CameraStreamer(CameraStreamer(target(text)?)))
            }
            Self::Whep(text) => Some(Signaling::Whep(Whep(target(text)?))),
        }
    }

    pub(in crate::printers) async fn read(
        &self,
        peer: IpAddr,
        feed: &camera::Feed,
    ) -> camera::Failure {
        let Some(signaling) = self.open(peer) else {
            return camera::Failure::Unsupported;
        };
        let port = match &signaling {
            Signaling::CameraStreamer(CameraStreamer(target)) | Signaling::Whep(Whep(target)) => {
                target.url.port_or_known_default()
            }
        };
        let Some(port) = port else {
            return camera::Failure::Unsupported;
        };
        transport::receive(signaling, (peer, port).into(), feed).await
    }
}

/// A configured loopback proxy may point back at its own port, not at
/// unrelated local services. Apply this to both advertised and early ICE.
fn permits(printer: std::net::SocketAddr, media: std::net::SocketAddr) -> bool {
    printer.ip() == media.ip()
        && media.port() >= 1024
        && (!printer.ip().is_loopback() || printer.port() == media.port())
}

enum Signaling {
    CameraStreamer(CameraStreamer),
    Whep(Whep),
}

struct CameraStreamer(Target);
struct Whep(Target);

struct Target {
    url: Url,
    client: Client,
}

impl Printer {
    /// Use the original list entry, never the U1's MJPEG alternative. Construct
    /// the client only on demand; discovery must not probe any camera.
    pub(super) fn signaling(&self, entry: &Entry) -> Option<Endpoint> {
        let stream = entry.stream_url.as_deref()?;
        let snapshot = entry.snapshot_url.as_deref().unwrap_or_default();
        if !entry.enabled || stream == snapshot || !entry.valid_fields(stream, snapshot) {
            return None;
        }
        let mut url = self.verified_stream(stream)?;
        if !matches!(url.scheme(), "http" | "https") || !simple_path(url.path()) {
            return None;
        }
        endpoint(&entry.service.to_ascii_lowercase(), &mut url)
    }
}

fn endpoint(service: &str, url: &mut Url) -> Option<Endpoint> {
    match service {
        "webrtc-camerastreamer" if url.path().ends_with("/webrtc") && url.query().is_none() => {
            return (url.as_str().len() <= MAX_URL)
                .then(|| Endpoint::CameraStreamer(url.to_string()));
        }
        "webrtc-go2rtc" if go2rtc(url) => {}
        "webrtc-mediamtx" if url.query().is_none() => {
            let path = url.path().trim_end_matches('/');
            let name = path.strip_suffix("/whep").unwrap_or(path);
            if name.is_empty() || name.ends_with("/whip") {
                return None;
            }
            url.set_path(&format!("{name}/whep"));
        }
        _ => return None,
    }
    (url.as_str().len() <= MAX_URL).then(|| Endpoint::Whep(url.to_string()))
}

// POST only to known signaling paths. In particular, never post to a player,
// a control page or the go2rtc `dst` (publishing) API.
fn simple_path(path: &str) -> bool {
    !path.contains("//")
        && path
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"/._-".contains(&b))
}

fn go2rtc(url: &Url) -> bool {
    url.path().ends_with("/api/webrtc")
        && url
            .query()
            .and_then(|query| query.strip_prefix("src="))
            .is_some_and(|src| !src.is_empty() && simple_path(src))
}

impl Target {
    fn new(url: Url, peer: IpAddr) -> Option<Self> {
        if url.as_str().len() > MAX_URL {
            return None;
        }
        let client = camera::pinned_http(&url, peer)?
            .retry(reqwest::retry::never())
            .timeout(POST_TIMEOUT)
            .build()
            .ok()?;
        Some(Self { url, client })
    }

    async fn post(
        &self,
        kind: &str,
        bytes: Vec<u8>,
        status: StatusCode,
    ) -> Result<(Vec<u8>, Option<Resource>), Error> {
        if bytes.len() > MAX_BODY || (kind == JSON && bytes.len() > MAX_JSON_REQUEST) {
            return Err(Error::Invalid);
        }
        let response = self
            .client
            .post(self.url.clone())
            .header(header::CONTENT_TYPE, kind)
            .header(header::ACCEPT, kind)
            .body(bytes)
            .send()
            .await
            .map_err(|_transport| Error::Unavailable)?;
        if response.status() != status {
            return Err(Error::Unavailable);
        }
        let resource = Resource::from_response(self, &response);
        let body = Self::body(response, kind).await?;
        Ok((body, resource))
    }

    async fn body(mut response: reqwest::Response, kind: &str) -> Result<Vec<u8>, Error> {
        let mut types = response.headers().get_all(header::CONTENT_TYPE).iter();
        let media = types
            .next()
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.split(';').next())
            .ok_or(Error::Invalid)?;
        if !media.trim().eq_ignore_ascii_case(kind) || types.next().is_some() {
            return Err(Error::Invalid);
        }
        let mut body = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_transport| Error::Unavailable)?
        {
            if chunk.len() > MAX_BODY - body.len() {
                return Err(Error::Invalid);
            }
            body.extend_from_slice(&chunk);
        }
        Ok(body)
    }

    async fn json(&self, request: Value) -> Result<Vec<u8>, Error> {
        self.post(JSON, request.to_string().into_bytes(), StatusCode::OK)
            .await
            .map(|(body, _)| body)
    }
}

/// A one-use reply address: the ID is opaque JSON data and the target stays
/// the same even if the camera includes links or ICE servers in its response.
struct Pending {
    reply: Reply,
    offer: RemoteSdp,
}

struct Reply {
    target: Target,
    id: String,
}

#[derive(Deserialize)]
struct Offer {
    r#type: String,
    id: String,
    sdp: String,
    error: Option<serde::de::IgnoredAny>,
}

impl CameraStreamer {
    async fn request(self) -> Result<Pending, Error> {
        // No STUN/TURN, no keepalive data-channel obligation. Bound the
        // lifetime of an abandoned session on servers supporting timeout_s.
        let request = json!({"type":"request","iceServers":[],"keepAlive":false,"timeout_s":900});
        let response = self.0.json(request).await?;
        let offer: Offer =
            serde_json::from_slice(&response).map_err(|_malformed| Error::Invalid)?;
        if offer.r#type != "offer" || offer.error.is_some() || !super::valid_uid(&offer.id) {
            return Err(Error::Invalid);
        }
        Ok(Pending {
            reply: Reply {
                target: self.0,
                id: offer.id,
            },
            offer: RemoteSdp::parse(offer.sdp)?,
        })
    }
}

impl Reply {
    async fn answer(self, local_sdp: &str) -> Result<(), Error> {
        description::local(local_sdp, MAX_JSON_REQUEST)?;
        let answer = json!({"type":"answer","id":self.id,"sdp":local_sdp});
        let response = self.target.json(answer).await?;
        let ack: Value = serde_json::from_slice(&response).map_err(|_malformed| Error::Invalid)?;
        // ayufan returns {}; paxx returns {"type":"ok"} and also uses 200
        // for application errors such as an expired client ID.
        if ack == json!({}) || ack == json!({"type":"ok"}) {
            Ok(())
        } else {
            Err(Error::Invalid)
        }
    }
}

impl Whep {
    async fn offer(self, local_sdp: &str) -> Result<(RemoteSdp, Option<Resource>), Error> {
        description::local(local_sdp, MAX_BODY)?;
        // go2rtc need not return Location. Never follow Link.
        let (answer, resource) = self
            .0
            .post(SDP, local_sdp.as_bytes().to_vec(), StatusCode::CREATED)
            .await?;
        let remote =
            RemoteSdp::parse(String::from_utf8(answer).map_err(|_not_utf8| Error::Invalid)?)?;
        Ok((remote, resource))
    }
}
