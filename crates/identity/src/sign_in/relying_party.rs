//! The workshop as a passkey relying party, which exists only at an address browsers offer
//! passkeys at.

use axum::http::StatusCode;
use axum::response::Response;
use url::Url;
use webauthn_rs::Webauthn;
use webauthn_rs::WebauthnBuilder;

use super::passkeys::refused;
use crate::Product;
use crate::app::AppState;

pub fn relying_party(state: &AppState) -> Option<Webauthn> {
    build(&state.public_url, state.product)
}

/// The workshop as a passkey's relying party, when browsers offer passkeys at its address: https
/// at a domain name, or `localhost`. None at a bare IP address or plain http elsewhere. At
/// `localhost` any port is the workshop, so a development server in front of it works too.
fn build(public_url: &str, product: Product) -> Option<Webauthn> {
    let origin = Url::parse(public_url).ok()?;
    let host = origin.domain()?;
    if origin.scheme() != "https" && host != "localhost" {
        return None;
    }
    WebauthnBuilder::new(host, &origin)
        .ok()?
        .rp_name(product.name())
        .allow_any_port(host == "localhost")
        .build()
        .ok()
}

/// The relying party, or a refusal when this address cannot hold passkeys.
pub(super) fn available(state: &AppState) -> Result<Webauthn, Response> {
    relying_party(state).ok_or_else(|| refused(StatusCode::NOT_FOUND, "unavailable"))
}

#[cfg(test)]
mod tests {
    use super::{Product, build};

    #[test]
    fn passkeys_need_https_at_a_domain_name_or_localhost() {
        let relying_party = |url| build(url, Product::Prism3D);
        assert!(relying_party("https://workshop.example").is_some());
        assert!(relying_party("https://workshop.example:8443").is_some());
        assert!(relying_party("http://localhost:8080").is_some());
        assert!(relying_party("http://127.0.0.1:8080").is_none());
        assert!(relying_party("https://192.168.1.20").is_none());
        assert!(relying_party("http://workshop.example").is_none());
    }

    #[test]
    fn the_display_name_does_not_change_the_passkey_domain() {
        for product in [Product::Prism3D, Product::Filament] {
            let party = build("https://stock.example", product).unwrap();
            let (options, _) = party
                .start_passkey_registration(uuid::Uuid::new_v4(), "Ada", "Ada", None)
                .unwrap();
            assert_eq!(options.public_key.rp.name, product.name());
            assert_eq!(options.public_key.rp.id, "stock.example");
        }
    }
}
