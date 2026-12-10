//! Printer cameras. Prism3D opens each camera once, however many people watch it, and passes it
//! on: an RTSP camera, or a Bambu printer's own camera over TLS, as fragmented MP4 over a
//! WebSocket, and an MJPEG camera as MJPEG. The camera's address, which may hold its password,
//! stays on the server.

mod bambu;
mod chamber;
mod failure;
mod feed;
mod fmp4;
mod http;
mod mjpeg;
mod pieces;
mod queue;
mod relay;
mod rtsp;
mod still;

use std::time::Duration;

use serde::Serialize;
use url::Url;

pub use feed::Cameras;
pub use http::routes;

/// How long a camera may take to answer, and to send its next frame, before it counts as
/// unreachable.
const WAIT: Duration = Duration::from_secs(10);

/// How Prism3D shows a camera.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Rtsp,
    Mjpeg,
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

/// The camera a printer is watched through: the one saved for it, or else a Bambu printer's own,
/// on `bambu_port` if one is given rather than its model's own.
pub fn of(
    saved: Option<&str>,
    model: Option<&str>,
    address: &str,
    secret: Option<&str>,
    bambu_port: Option<u16>,
) -> Option<Url> {
    match saved {
        Some(saved) => parse(saved),
        None => bambu::camera(model?, address, secret?, bambu_port),
    }
}

/// The printer's camera, found as the camera routes find it, or `None` when it has none.
pub(crate) async fn of_printer(
    pool: &sqlx::PgPool,
    cameras: &Cameras,
    id: uuid::Uuid,
) -> Result<Option<Url>, sqlx::Error> {
    let Some(source) = crate::printers::store::camera(pool, id).await? else {
        return Ok(None);
    };
    Ok(of(
        source.saved.as_deref(),
        source.model.as_deref(),
        &source.address,
        source.secret.as_deref(),
        cameras.bambu_port(),
    ))
}

/// What the card shows of a printer's camera, found as `of` finds it.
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
        "rtsp" | bambu::SCHEME => Kind::Rtsp,
        "http" | "https" if !url.path().to_ascii_lowercase().ends_with(".m3u8") => Kind::Mjpeg,
        bambu::CHAMBER_SCHEME => Kind::Mjpeg,
        _ => Kind::Unsupported,
    }
}

/// What the card shows of a saved camera: its kind, and its address without the user name,
/// password, or query, any of which may hold a secret.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct View {
    pub kind: Kind,
    pub shown: String,
}

pub fn view(saved: &str) -> Option<View> {
    let url = parse(saved)?;
    Some(View {
        kind: kind(&url),
        shown: shown(&url),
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
