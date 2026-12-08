//! A Bambu printer's own camera. The X1, P2S, H2, and H3C serve H.264 over RTSP with TLS on port
//! 322, signed in as `bblp` with the printer's LAN access code, while LAN Mode Liveview is on.
//! The printer's certificate comes from Bambu's own authority, so it is accepted for this camera
//! only, as it is for the printer's MQTT.
//!
//! Inside Prism3D the camera's address has its own scheme, `bambu`, which a person cannot enter, so
//! only a Bambu printer's own camera is read without a certificate check.

use url::Url;

use super::Kind;
use super::View;
use super::shown;

/// The scheme of a Bambu printer's own camera inside Prism3D.
pub const SCHEME: &str = "bambu";

/// The port a Bambu printer serves its camera on.
pub const PORT: u16 = 322;

const PATH: &str = "/streaming/live/1";

/// The models whose camera is RTSP over TLS. The A1 and P1 send JPEG frames on port 6000 instead.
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

/// The camera of a Bambu printer of `model` at `address`, on `port`, signed in with
/// `access_code`. The address may name the printer's MQTT port, which the camera does not use.
pub fn camera(model: &str, address: &str, access_code: &str, port: u16) -> Option<Url> {
    let mut url = place(model, address, port)?;
    url.set_username("bblp").ok()?;
    url.set_password(Some(access_code)).ok()?;
    Some(url)
}

/// What the card shows of the camera of a Bambu printer of `model` at `address`.
pub fn view(model: &str, address: &str) -> Option<View> {
    let mut url = place(model, address, PORT)?;
    url.set_scheme("rtsps").ok()?;
    Some(View {
        kind: Kind::Rtsp,
        shown: shown(&url),
    })
}

fn place(model: &str, address: &str, port: u16) -> Option<Url> {
    if !RTSPS.contains(&model) {
        return None;
    }
    let printer = Url::parse(&format!("{SCHEME}://{}", address.trim())).ok()?;
    let host = printer.host_str().filter(|host| !host.is_empty())?;
    Url::parse(&format!("{SCHEME}://{host}:{port}{PATH}")).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_h3c_camera_is_rtsps_on_port_322_signed_in_as_bblp() {
        let url = camera("bambu-h3c", "192.168.19.80", "1234abcd", PORT).unwrap();
        assert_eq!(
            url.as_str(),
            "bambu://bblp:1234abcd@192.168.19.80:322/streaming/live/1"
        );
    }

    #[test]
    fn the_printers_mqtt_port_is_not_the_cameras() {
        let url = camera("bambu-x1c", "127.0.0.1:18883", "code", 10322).unwrap();
        assert_eq!(url.host_str(), Some("127.0.0.1"));
        assert_eq!(url.port(), Some(10322));
    }

    #[test]
    fn an_access_code_with_url_characters_survives() {
        let url = camera("bambu-h2d", "printer.local", "a@b:c/d", PORT).unwrap();
        assert_eq!(
            urlencoding::decode(url.password().unwrap()).unwrap(),
            "a@b:c/d"
        );
    }

    #[test]
    fn only_models_with_an_rtsps_camera_have_one_here() {
        assert!(camera("bambu-a1", "192.168.19.81", "code", PORT).is_none());
        assert!(camera("bambu-p1s", "192.168.19.81", "code", PORT).is_none());
        assert!(camera("prusa-core-one", "192.168.19.81", "code", PORT).is_none());
    }

    #[test]
    fn the_card_sees_an_rtsps_address_without_the_access_code() {
        let view = view("bambu-h3c", "192.168.19.80:8883").unwrap();
        assert_eq!(view.kind, Kind::Rtsp);
        assert_eq!(view.shown, "rtsps://192.168.19.80:322/streaming/live/1");
    }
}
