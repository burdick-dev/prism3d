//! A Bambu printer's own camera, while LAN Mode Liveview is on, signed in as `bblp` with the
//! printer's LAN access code. The X1, P2S, H2, and H3C serve H.264 over RTSP with TLS on port 322;
//! the A1 and P1 send JPEG frames over TLS on port 6000. The printer's certificate comes from
//! Bambu's own authority, so it is accepted for this camera only, as it is for the printer's MQTT.
//!
//! Inside Prism3D the camera's address has its own scheme, `bambu` or `bambu-chamber`, which a
//! person cannot enter, so only a Bambu printer's own camera is read without a certificate check.

use url::Url;

use super::View;
use super::shown;

/// The scheme of a Bambu printer's own RTSPS camera inside Prism3D.
pub const SCHEME: &str = "bambu";

/// The scheme of an A1 or P1's camera inside Prism3D.
pub const CHAMBER_SCHEME: &str = "bambu-chamber";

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

/// The camera of a Bambu printer of `model` at `address`, signed in with `access_code`, on `port`
/// if one is given rather than the model's own. The address may name the printer's MQTT port,
/// which the camera does not use.
pub fn camera(model: &str, address: &str, access_code: &str, port: Option<u16>) -> Option<Url> {
    let mut url = place(model, address, port)?;
    url.set_username("bblp").ok()?;
    url.set_password(Some(access_code)).ok()?;
    Some(url)
}

/// What the card shows of the camera of a Bambu printer of `model` at `address`.
pub fn view(model: &str, address: &str) -> Option<View> {
    let mut url = place(model, address, None)?;
    let kind = super::kind(&url);
    if url.scheme() == SCHEME {
        url.set_scheme("rtsps").ok()?;
    }
    Some(View {
        kind,
        shown: shown(&url),
    })
}

fn place(model: &str, address: &str, port: Option<u16>) -> Option<Url> {
    let (scheme, own_port, path) = if RTSPS.contains(&model) {
        (SCHEME, PORT, PATH)
    } else if CHAMBER.contains(&model) {
        (CHAMBER_SCHEME, CHAMBER_PORT, "/")
    } else {
        return None;
    };
    let printer = Url::parse(&format!("{SCHEME}://{}", address.trim())).ok()?;
    let host = printer.host_str().filter(|host| !host.is_empty())?;
    let port = port.unwrap_or(own_port);
    Url::parse(&format!("{scheme}://{host}:{port}{path}")).ok()
}

#[cfg(test)]
mod tests {
    use super::super::Kind;
    use super::*;

    #[test]
    fn an_h3c_camera_is_rtsps_on_port_322_signed_in_as_bblp() {
        let url = camera("bambu-h3c", "192.168.19.80", "1234abcd", None).unwrap();
        assert_eq!(
            url.as_str(),
            "bambu://bblp:1234abcd@192.168.19.80:322/streaming/live/1"
        );
    }

    #[test]
    fn the_printers_mqtt_port_is_not_the_cameras() {
        let url = camera("bambu-x1c", "127.0.0.1:18883", "code", Some(10322)).unwrap();
        assert_eq!(url.host_str(), Some("127.0.0.1"));
        assert_eq!(url.port(), Some(10322));
    }

    #[test]
    fn an_access_code_with_url_characters_survives() {
        let url = camera("bambu-h2d", "printer.local", "a@b:c/d", None).unwrap();
        assert_eq!(
            urlencoding::decode(url.password().unwrap()).unwrap(),
            "a@b:c/d"
        );
    }

    #[test]
    fn an_a1_or_p1_camera_is_jpeg_frames_on_port_6000() {
        for model in ["bambu-a1", "bambu-a1-mini", "bambu-p1p", "bambu-p1s"] {
            let url = camera(model, "192.168.19.81", "1234abcd", None).unwrap();
            assert_eq!(
                url.as_str(),
                "bambu-chamber://bblp:1234abcd@192.168.19.81:6000/"
            );
        }
        let view = view("bambu-p1s", "192.168.19.81").unwrap();
        assert_eq!(view.kind, Kind::Mjpeg);
        assert_eq!(view.shown, "bambu-chamber://192.168.19.81:6000/");
    }

    #[test]
    fn a_printer_that_is_not_a_bambu_has_no_camera_here() {
        assert!(camera("prusa-core-one", "192.168.19.81", "code", None).is_none());
        assert!(view("snapmaker-u1", "192.168.19.81").is_none());
    }

    #[test]
    fn the_card_sees_an_rtsps_address_without_the_access_code() {
        let view = view("bambu-h3c", "192.168.19.80:8883").unwrap();
        assert_eq!(view.kind, Kind::Rtsp);
        assert_eq!(view.shown, "rtsps://192.168.19.80:322/streaming/live/1");
    }
}
