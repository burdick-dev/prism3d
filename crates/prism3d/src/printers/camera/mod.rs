//! Printer cameras. Prism3D opens each camera once, however many people watch it, and passes it
//! on: WebRTC, RTSP or a Bambu printer's own camera over TLS as fragmented MP4 over a
//! WebSocket, and an MJPEG camera as MJPEG. The camera's address, which may hold its password,
//! stays on the server.

mod bambu;
mod buddy;
mod chamber;
mod discovery;
mod failure;
mod feed;
mod fmp4;
mod h264;
mod http;
mod mjpeg;
mod pieces;
mod queue;
mod relay;
mod rtsp;
mod source;
mod still;

use std::time::Duration;

use serde::Serialize;
use url::Url;

pub(crate) use buddy::routes as buddy_camera_routes;
pub(super) use discovery::{Choices, Discovery};
pub(super) use failure::Failure;
pub use feed::Cameras;
pub(super) use h264::Video;
pub use http::routes;
pub(super) use pieces::Feed;
pub(super) use source::of_printer;

/// How long a camera may take to answer, and to send its next frame, before it counts as
/// unreachable.
const WAIT: Duration = Duration::from_secs(10);

/// Discovery checked this URL against the direct Moonraker peer. Keep the
/// original Host and TLS name without a second DNS lookup. A literal would
/// bypass reqwest's resolver, so it must already name that peer.
pub(super) fn pinned_http(url: &Url, peer: std::net::IpAddr) -> Option<reqwest::ClientBuilder> {
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return None;
    }
    let client = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none());
    match url.host()? {
        url::Host::Domain(host) => Some(client.resolve(host, (peer, 0).into())),
        url::Host::Ipv4(ip) if ip == peer => Some(client),
        url::Host::Ipv6(ip) if ip == peer => Some(client),
        _ => None,
    }
}

/// How Prism3D shows a camera.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Rtsp,
    Mjpeg,
    Webrtc,
    /// An address Prism3D can save but not yet show: RTSP over TLS entered by hand, or an HLS
    /// playlist.
    Unsupported,
}

/// A camera address a person entered, if it is one Prism3D can save.
pub fn parse(entered: &str) -> Option<Url> {
    let url = Url::parse(entered.trim()).ok()?;
    let known = matches!(url.scheme(), "rtsp" | "rtsps" | "http" | "https");
    (known && url.host_str().is_some_and(|host| !host.is_empty())).then_some(url)
}

/// What the card shows of a printer's camera, found as `of_printer` finds it.
pub fn shown_for(
    saved: Option<&str>,
    model: Option<&str>,
    address: &str,
    has_secret: bool,
) -> Option<View> {
    match saved {
        Some(saved) => view(saved),
        None if has_secret => bambu::view(model?, address),
        None => None,
    }
}

pub fn kind(url: &Url) -> Kind {
    match url.scheme() {
        "rtsp" => Kind::Rtsp,
        "http" | "https" if !url.path().to_ascii_lowercase().ends_with(".m3u8") => Kind::Mjpeg,
        _ => Kind::Unsupported,
    }
}

/// What the card shows of a saved camera: its kind, and its address without the user name,
/// password, or query, any of which may hold a secret.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct View {
    pub kind: Kind,
    pub shown: String,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    mjpeg_fallback: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    orientation: Option<discovery::Orientation>,
}

pub fn view(saved: &str) -> Option<View> {
    let url = parse(saved)?;
    Some(View {
        kind: kind(&url),
        shown: shown(&url),
        mjpeg_fallback: false,
        orientation: None,
    })
}

/// The address without the user name, password, or query, any of which may hold a secret.
fn shown(url: &Url) -> String {
    let mut shown = url.clone();
    let _ = shown.set_username("");
    let _ = shown.set_password(None);
    shown.set_query(None);
    shown.set_fragment(None);
    shown.to_string()
}

/// The address without its user name and password, and those, percent-decoded.
fn credentials(url: &Url) -> (Url, Option<(String, String)>) {
    let decode = |text: &str| {
        urlencoding::decode(text).map_or_else(|_| text.to_string(), |text| text.into_owned())
    };
    let user = (!url.username().is_empty()).then(|| {
        (
            decode(url.username()),
            url.password().map(decode).unwrap_or_default(),
        )
    });
    let mut bare = url.clone();
    let _ = bare.set_username("");
    let _ = bare.set_password(None);
    (bare, user)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_rtsp_and_http_addresses_with_a_host_are_saved() {
        assert!(parse(" rtsp://192.168.1.20:554/stream1 ").is_some());
        assert!(parse("http://u1.local:8080/webcam/?action=stream").is_some());
        assert!(parse("rtsps://camera.local/live").is_some());
        assert!(parse("ftp://camera.local/live").is_none());
        assert!(parse("camera.local/live").is_none());
        assert!(parse("rtsp:///stream").is_none());
    }

    #[test]
    fn rtsp_and_mjpeg_are_shown_and_rtsps_and_hls_are_not_yet() {
        let kind_of = |text: &str| kind(&parse(text).unwrap());
        assert_eq!(kind_of("rtsp://camera/stream"), Kind::Rtsp);
        assert_eq!(kind_of("http://camera/?action=stream"), Kind::Mjpeg);
        assert_eq!(kind_of("rtsps://camera/stream"), Kind::Unsupported);
        assert_eq!(kind_of("https://camera/live/index.m3u8"), Kind::Unsupported);
        assert_eq!(kind_of("https://camera/live/INDEX.M3U8"), Kind::Unsupported);
    }

    #[test]
    fn the_card_sees_the_address_without_its_secrets() {
        let shown = view("rtsp://admin:hunter2@192.168.1.20:554/stream1?token=abc").unwrap();
        assert_eq!(shown.shown, "rtsp://192.168.1.20:554/stream1");
        assert_eq!(shown.kind, Kind::Rtsp);
    }

    #[test]
    fn credentials_are_taken_out_of_the_address_and_decoded() {
        let url = parse("rtsp://ad%40min:p%3Ass@camera/stream").unwrap();
        let (bare, user) = credentials(&url);
        assert_eq!(bare.as_str(), "rtsp://camera/stream");
        assert_eq!(user, Some(("ad@min".to_string(), "p:ss".to_string())));
        assert_eq!(credentials(&parse("rtsp://camera/s").unwrap()).1, None);
    }
}
