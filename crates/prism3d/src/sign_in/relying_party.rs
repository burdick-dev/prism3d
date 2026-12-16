//! The workshop as a passkey relying party, which exists only at an address browsers offer
//! passkeys at.

use axum::http::StatusCode;
use axum::response::Response;
use url::Url;
use webauthn_rs::Webauthn;
use webauthn_rs::WebauthnBuilder;

use super::passkeys::refused;
use crate::app::AppState;

/// The workshop as a passkey's relying party, when browsers offer passkeys at its address: https
/// at a domain name, or `localhost`. None at a bare IP address or plain http elsewhere. At
/// `localhost` any port is the workshop, so a development server in front of it works too.
pub fn relying_party(public_url: &str) -> Option<Webauthn> {
    let origin = Url::parse(public_url).ok()?;
    let host = origin.domain()?;
    if origin.scheme() != "https" && host != "localhost" {
        return None;
    }
    WebauthnBuilder::new(host, &origin)
        .ok()?
        .rp_name("Prism3D")
        .allow_any_port(host == "localhost")
        .build()
        .ok()
}

/// The relying party, or a refusal when this address cannot hold passkeys.
pub(super) fn available(state: &AppState) -> Result<Webauthn, Response> {
    relying_party(&state.public_url).ok_or_else(|| refused(StatusCode::NOT_FOUND, "unavailable"))
}

#[cfg(test)]
mod tests {
    use super::relying_party;

    #[test]
    fn passkeys_need_https_at_a_domain_name_or_localhost() {
        assert!(relying_party("https://workshop.example").is_some());
        assert!(relying_party("https://workshop.example:8443").is_some());
        assert!(relying_party("http://localhost:8080").is_some());
        assert!(relying_party("http://127.0.0.1:8080").is_none());
        assert!(relying_party("https://192.168.1.20").is_none());
        assert!(relying_party("http://workshop.example").is_none());
    }
}
