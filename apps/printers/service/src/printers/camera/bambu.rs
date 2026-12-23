//! A Bambu printer's own camera, while LAN Mode Liveview is on, signed in as `bblp` with the
//! printer's LAN access code. The X1, P2S, H2, and H3C serve H.264 over RTSP with TLS on port 322;
//! the A1 and P1 send JPEG frames over TLS on port 6000. Both use the same manufacturer trust
//! and printer serial check as MQTT before sending the access code.
//!
//! Inside Prism3D these camera addresses use `bambu` or `bambu-chamber` to tell the transports
//! apart. Neither scheme can be entered as a custom camera address.

use url::Url;

use super::Kind;
use super::View;
use super::shown;

/// The scheme of a Bambu printer's own RTSPS camera inside Prism3D.
const SCHEME: &str = "bambu";

/// The scheme of an A1 or P1's camera inside Prism3D.
const CHAMBER_SCHEME: &str = "bambu-chamber";

/// The port a Bambu printer serves its RTSPS camera on.
pub const PORT: u16 = 322;

/// The port an A1 or P1 sends its camera's frames on.
pub const CHAMBER_PORT: u16 = 6000;

const PATH: &str = "/streaming/live/1";

/// The models whose camera is RTSP over TLS.
const RTSPS: &[&str] = &[
    "bambu-x1c",
    "bambu-x1",
    "bambu-x1e",
    "bambu-p2s",
    "bambu-h2d",
    "bambu-h2d-pro",
    "bambu-h2s",
    "bambu-h2c",
    "bambu-h3c",
];

/// The models whose camera sends JPEG frames on port 6000.
const CHAMBER: &[&str] = &["bambu-a1", "bambu-a1-mini", "bambu-p1p", "bambu-p1s"];

#[derive(Clone, Copy)]
pub(super) enum Transport {
    Rtsp,
    Jpeg,
}

impl Transport {
    pub(super) fn kind(self) -> Kind {
        match self {
            Self::Rtsp => Kind::Rtsp,
            Self::Jpeg => Kind::Mjpeg,
        }
    }
}

#[derive(Clone)]
pub(in crate::printers) struct Camera {
    pub(super) url: Url,
    pub(super) transport: Transport,
}

/// What the card shows of the camera of a Bambu printer of `model` at `address`.
pub fn view(model: &str, address: &str) -> Option<View> {
    let Camera { mut url, transport } = place(model, address, None)?;
    if matches!(transport, Transport::Rtsp) {
        url.set_scheme("rtsps").ok()?;
    }
    Some(View {
        kind: transport.kind(),
        revision: None,
        still_revision: None,
        shown: shown(&url),
        mjpeg_fallback: false,
        orientation: None,
    })
}

/// A printer's camera, on `port` if given. An MQTT port in the printer address is ignored.
pub(super) fn place(model: &str, address: &str, port: Option<u16>) -> Option<Camera> {
    let (transport, scheme, own_port, path) = if RTSPS.contains(&model) {
        (Transport::Rtsp, SCHEME, PORT, PATH)
    } else if CHAMBER.contains(&model) {
        (Transport::Jpeg, CHAMBER_SCHEME, CHAMBER_PORT, "/")
    } else {
        return None;
    };
    let printer = Url::parse(&format!("{SCHEME}://{}", address.trim())).ok()?;
    let host = printer.host_str().filter(|host| !host.is_empty())?;
    let port = port.unwrap_or(own_port);
    let url = Url::parse(&format!("{scheme}://{host}:{port}{path}")).ok()?;
    Some(Camera { url, transport })
}

#[cfg(test)]
mod tests {
    use super::super::Kind;
    use super::*;

    #[test]
    fn an_h3c_camera_is_rtsps_on_port_322() {
        let Camera { url, transport } = place("bambu-h3c", "192.0.2.80", None).unwrap();
        assert_eq!(transport.kind(), Kind::Rtsp);
        assert_eq!(url.as_str(), "bambu://192.0.2.80:322/streaming/live/1");
    }

    #[test]
    fn the_printers_mqtt_port_is_not_the_cameras() {
        let url = place("bambu-x1c", "127.0.0.1:18883", Some(10322))
            .unwrap()
            .url;
        assert_eq!(url.host_str(), Some("127.0.0.1"));
        assert_eq!(url.port(), Some(10322));
    }

    #[test]
    fn an_a1_or_p1_camera_is_jpeg_frames_on_port_6000() {
        for model in ["bambu-a1", "bambu-a1-mini", "bambu-p1p", "bambu-p1s"] {
            let Camera { url, transport } = place(model, "192.168.19.81", None).unwrap();
            assert_eq!(transport.kind(), Kind::Mjpeg);
            assert_eq!(url.as_str(), "bambu-chamber://192.168.19.81:6000/");
        }
        let view = view("bambu-p1s", "192.168.19.81").unwrap();
        assert_eq!(view.kind, Kind::Mjpeg);
        assert_eq!(view.shown, "bambu-chamber://192.168.19.81:6000/");
    }

    #[test]
    fn a_printer_that_is_not_a_bambu_has_no_camera_here() {
        assert!(place("prusa-core-one", "192.168.19.81", None).is_none());
        assert!(view("snapmaker-u1", "192.168.19.81").is_none());
    }

    #[test]
    fn the_card_sees_an_rtsps_address_without_the_access_code() {
        let view = view("bambu-h3c", "192.0.2.80:8883").unwrap();
        assert_eq!(view.kind, Kind::Rtsp);
        assert_eq!(view.shown, "rtsps://192.0.2.80:322/streaming/live/1");
    }
}
