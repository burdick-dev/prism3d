//! Moonraker's configured webcams, not a scan. Discovery reads only the list;
//! the camera relay makes the first media request if somebody chooses to watch.

use std::collections::HashSet;
use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use url::{Host, Url};

use super::request;
use crate::printers::{camera, direct_client};

const MAX_BYTES: usize = 64 * 1024;
const MAX_CAMERAS: usize = 32;
const MAX_URL: usize = 2048;

/// Private cache record. Never log or return this record: even a camera URL
/// without user info may have a secret in its path or query.
#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug)]
pub(in crate::printers) struct Webcam {
    pub uid: String,
    pub name: String,
    pub service: String,
    pub enabled: bool,
    /// Direct media (including a U1's MJPEG alternative), never a signaling URL.
    pub url: Option<String>,
    pub signaling: Option<webrtc::Endpoint>,
    pub peer: IpAddr,
    pub rotation: u16,
    pub flip_horizontal: bool,
    pub flip_vertical: bool,
    pub aspect_ratio: Option<String>,
}

impl Webcam {
    pub fn playable(&self) -> bool {
        self.enabled && (self.url.is_some() || self.signaling.is_some())
    }
}

/// `None` means no trustworthy report. Only an explicit empty list means
/// Moonraker has no configured cameras.
pub(in crate::printers) async fn discover(
    address: &str,
    token: Option<&str>,
    is_u1: bool,
) -> Option<Vec<Webcam>> {
    let api = Url::parse(address).ok()?;
    if !matches!(api.scheme(), "http" | "https")
        || api.path() != "/"
        || address.contains(['@', '?', '#', '\\'])
    {
        return None;
    }
    let endpoint = api.join("/server/webcams/list").ok()?;
    let mut response = request(direct_client()?, endpoint.as_str(), token)
        .timeout(Duration::from_secs(1))
        .send()
        .await
        .ok()?;
    if response.status() != reqwest::StatusCode::OK {
        return None;
    }
    let printer = Printer::new(api, response.remote_addr()?, is_u1)?;
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if body.len() + chunk.len() > MAX_BYTES {
            return None;
        }
        body.extend_from_slice(&chunk);
    }
    printer.parse(&body)
}

#[derive(Deserialize)]
struct Reply {
    result: List,
}

#[derive(Deserialize)]
struct List {
    webcams: Vec<Entry>,
}

#[derive(Deserialize)]
struct Entry {
    uid: String,
    name: String,
    service: String,
    enabled: bool,
    stream_url: Option<String>,
    snapshot_url: Option<String>,
    rotation: Option<i64>,
    flip_horizontal: Option<bool>,
    flip_vertical: Option<bool>,
    aspect_ratio: Option<String>,
}

impl Entry {
    fn valid_fields(&self, stream: &str, snapshot: &str) -> bool {
        valid_uid(&self.service)
            && self.service.len() <= 48
            && stream.len() <= MAX_URL
            && snapshot.len() <= MAX_URL
            && ![stream, snapshot].contains(&self.name.as_str())
            && ![stream, snapshot].contains(&self.uid.as_str())
    }
}

pub(in crate::printers) fn valid_uid(uid: &str) -> bool {
    (1..=128).contains(&uid.len())
        && uid
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

fn valid_name(name: &str) -> bool {
    name.len() <= 128
        && name.chars().any(char::is_alphanumeric)
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || " .-_()[]#+'".contains(c))
}

fn valid_ratio(ratio: &str) -> bool {
    let dimension = |n: &str| {
        (1..=4).contains(&n.len()) && !n.starts_with('0') && n.bytes().all(|b| b.is_ascii_digit())
    };
    ratio
        .split_once(':')
        .is_some_and(|(w, h)| dimension(w) && dimension(h))
}

struct Printer {
    web: Url,
    peer: SocketAddr,
    is_u1: bool,
}

impl Printer {
    fn new(mut web: Url, peer: SocketAddr, is_u1: bool) -> Option<Self> {
        // A reverse proxy may serve both APIs on the configured port. Only
        // Moonraker's own default port is known not to be the web origin.
        if web.port() == Some(7125) {
            web.set_port(None).ok()?;
        }
        Some(Self { web, peer, is_u1 })
    }

    fn parse(&self, body: &[u8]) -> Option<Vec<Webcam>> {
        let entries = serde_json::from_slice::<Reply>(body).ok()?.result.webcams;
        if entries.len() > MAX_CAMERAS {
            return None;
        }
        // Never make a stored selection ambiguous or silently truncate a list.
        let mut seen = HashSet::new();
        let mut cameras = Vec::with_capacity(entries.len());
        for entry in entries {
            if !valid_uid(&entry.uid) || !seen.insert(entry.uid.clone()) {
                return None;
            }
            let mut camera = self.camera(entry)?;
            if !valid_name(&camera.name) {
                camera.name = format!("Camera {}", cameras.len() + 1);
            }
            cameras.push(camera);
        }
        Some(cameras)
    }

    fn camera(&self, entry: Entry) -> Option<Webcam> {
        let stream = entry.stream_url.as_deref().unwrap_or_default();
        let snapshot = entry.snapshot_url.as_deref().unwrap_or_default();
        if !entry.valid_fields(stream, snapshot) {
            return None;
        }
        let service = if !snapshot.is_empty() && (stream.is_empty() || stream == snapshot) {
            "snapshot".to_owned()
        } else {
            entry.service.to_ascii_lowercase()
        };
        let url = if entry.enabled {
            self.playable(&service, stream)
        } else {
            None
        };
        let signaling = self.signaling(&entry);
        Some(Webcam {
            uid: entry.uid,
            name: entry.name,
            service,
            enabled: entry.enabled,
            url,
            signaling,
            peer: self.peer.ip(),
            rotation: match entry.rotation {
                Some(degrees @ (90 | 180 | 270)) => degrees as u16,
                _ => 0,
            },
            flip_horizontal: entry.flip_horizontal.unwrap_or_default(),
            flip_vertical: entry.flip_vertical.unwrap_or_default(),
            aspect_ratio: entry.aspect_ratio.filter(|ratio| valid_ratio(ratio)),
        })
    }

    fn verified_stream(&self, stream: &str) -> Option<Url> {
        let url = resolve(&self.web, stream)?;
        self.same_printer(&url).then_some(url)
    }

    fn playable(&self, service: &str, stream: &str) -> Option<String> {
        let mut url = self.verified_stream(stream)?;
        match (service, camera::kind(&url)) {
            // RTSP has no HTTP Host header or TLS name to preserve.
            ("rtsp", camera::Kind::Rtsp) => url.set_ip_host(self.peer.ip()).ok()?,
            ("mjpegstreamer" | "mjpeg-streamer" | "mjpeg" | "mjpg", camera::Kind::Mjpeg)
                if !still_or_player(&url) => {}
            ("webrtc-camerastreamer", camera::Kind::Mjpeg) if self.is_u1 => {
                // paxx12's internal and USB camera paths. Do not guess this
                // alias for other WebRTC services, paths, printers or ports.
                if url.scheme() != self.web.scheme() || url.port() != self.web.port() {
                    return None;
                }
                let alternative = match url.path() {
                    "/webcam/webrtc" => "/webcam/stream.mjpg",
                    "/webcam2/webrtc" => "/webcam2/stream.mjpg",
                    _ => return None,
                };
                url.set_path(alternative);
            }
            _ => return None,
        }
        // For HTTP the relay pins DNS separately to keep Host and TLS SNI.
        (url.as_str().len() <= MAX_URL).then(|| url.to_string())
    }

    fn same_printer(&self, url: &Url) -> bool {
        let ip = self.peer.ip();
        let configured = literal(&self.web);
        if configured.is_some_and(|host| host != ip) {
            return false;
        }
        let same_name = self
            .web
            .host_str()
            .zip(url.host_str())
            .is_some_and(|(a, b)| a.eq_ignore_ascii_case(b));
        if !same_name && literal(url) != Some(ip) {
            return false;
        }
        if ip.is_loopback() {
            // A deliberately configured numeric loopback proxy may only
            // advertise itself, never a different service on this machine.
            return configured == Some(ip) && url.port_or_known_default() == Some(self.peer.port());
        }
        match ip {
            IpAddr::V4(addr) => addr.is_private(),
            IpAddr::V6(addr) => {
                // Exclude cloud metadata service ranges even within ULA.
                addr.is_unique_local()
                    && !matches!(addr.segments(), [0xfd00, 0xec2, ..] | [0xfd20, 0xce, ..])
            }
        }
    }
}

fn literal(url: &Url) -> Option<IpAddr> {
    match url.host()? {
        Host::Ipv4(ip) => Some(ip.into()),
        Host::Ipv6(ip) => Some(ip.into()),
        // `url` treats an RTSP IPv4 literal as an opaque domain.
        Host::Domain(name) => name.parse().ok(),
    }
}

fn valid_stream(stream: &str) -> bool {
    !stream.is_empty()
        && !stream.starts_with("//")
        && !stream.starts_with('?')
        && !stream.contains(['\\', '#'])
        && !stream.chars().any(|c| c.is_control() || c.is_whitespace())
}

fn resolve(web: &Url, stream: &str) -> Option<Url> {
    if !valid_stream(stream) {
        return None;
    }
    let url = if stream.split(['/', '?']).next()?.contains(':') {
        absolute(stream)?
    } else {
        web.join(stream).ok()?
    };
    (url.has_host() && url.port() != Some(0) && !url.path().starts_with("//")).then_some(url)
}

/// Don't let the URL parser repair broken absolute URLs into relative
/// paths, or silently drop an empty userinfo field.
fn absolute(stream: &str) -> Option<Url> {
    let authority = stream
        .split_once(':')?
        .1
        .strip_prefix("//")?
        .split(['/', '?'])
        .next()?;
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    Url::parse(stream).ok()
}

fn still_or_player(url: &Url) -> bool {
    let path = url.path().trim_end_matches('/').to_ascii_lowercase();
    [".jpg", ".jpeg", "/snapshot", "/webrtc", "/player"]
        .iter()
        .any(|ext| path.ends_with(ext))
        || url.query_pairs().any(|(name, value)| {
            name.eq_ignore_ascii_case("action") && value.eq_ignore_ascii_case("snapshot")
        })
}

#[cfg(test)]
mod tests;

pub(in crate::printers) mod webrtc;
