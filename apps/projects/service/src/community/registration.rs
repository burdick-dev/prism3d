use sha2::{Digest, Sha256};
use url::Url;
use uuid::Uuid;

use super::{CALLBACK, SERVICE, Vault, myminifactory};

pub(crate) struct Registration {
    pub(super) client: myminifactory::Client,
    pub(super) vault: Vault,
    pub(super) origin: String,
    pub(super) client_id: String,
}

impl Registration {
    pub(crate) fn from_lookup(lookup: &impl Fn(&str) -> Option<String>) -> Option<Self> {
        let id = lookup("PROJECT_MYMINIFACTORY_CLIENT_ID").unwrap_or_default();
        let secret = lookup("PROJECT_MYMINIFACTORY_CLIENT_SECRET").unwrap_or_default();
        if id.is_empty() && secret.is_empty() {
            return None;
        }
        let app = Self::configure(id, secret, lookup);
        if app.is_none() {
            tracing::warn!(
                "MyMiniFactory is disabled: check the app registration, public URL and community key"
            );
        }
        app
    }

    fn configure(
        client_id: String,
        secret: String,
        lookup: &impl Fn(&str) -> Option<String>,
    ) -> Option<Self> {
        if !valid(&client_id, 256) || client_id.contains(':') || !valid(&secret, 4096) {
            return None;
        }
        let origin = public_origin(&lookup("PRISM3D_PUBLIC_URL")?)?;
        let vault = community_vault(lookup)?;
        let client =
            myminifactory::Client::new(client_id.clone(), secret, format!("{origin}{CALLBACK}"))
                .ok()?;
        Some(Self {
            client,
            vault,
            origin,
            client_id,
        })
    }

    pub(super) fn purpose(&self, revision: Uuid) -> String {
        format!("community:{SERVICE}:{}:{revision}", self.client_id)
    }

    pub(super) fn state_hash(&self, state: &str) -> [u8; 32] {
        Sha256::digest(format!(
            "{SERVICE}\0{}\0{}\0{state}",
            self.client_id, self.origin
        ))
        .into()
    }
}

fn community_vault(lookup: &impl Fn(&str) -> Option<String>) -> Option<Vault> {
    let raw = lookup("PROJECT_COMMUNITY_KEY")?;
    if lookup("PROJECT_DISCOVER_KEY").as_deref() == Some(&raw) {
        return None;
    }
    Vault::from_base64(&raw)
}

fn valid(value: &str, max: usize) -> bool {
    !value.is_empty() && value.len() <= max && value.bytes().all(|b| b.is_ascii_graphic())
}

fn public_origin(raw: &str) -> Option<String> {
    let url = Url::parse(raw).ok()?;
    let origin = url.origin().ascii_serialization();
    match (url.scheme(), url.host_str()) {
        ("http", Some("localhost")) | ("https", Some(_)) => {}
        _ => return None,
    }
    (raw.trim_end_matches('/') == origin && origin.len() <= 1024).then_some(origin)
}

#[cfg(test)]
mod tests {
    use base64::{Engine, engine::general_purpose::STANDARD};

    use super::*;

    #[test]
    fn callback_requires_a_bare_https_origin_except_for_localhost() {
        assert_eq!(
            public_origin("http://localhost:8080/").as_deref(),
            Some("http://localhost:8080")
        );
        for invalid in [
            "http://workshop.example",
            "https://user@workshop.example",
            "https://workshop.example/path",
            "https://workshop.example/?query",
            "https://workshop.example/#fragment",
            "not a url",
        ] {
            assert!(public_origin(invalid).is_none());
        }
    }

    #[test]
    fn a_partial_registration_or_reused_search_key_cannot_enable_consent() {
        let mut bytes = [0; 32];
        getrandom::fill(&mut bytes).unwrap();
        let key = STANDARD.encode(bytes);
        let registration = |id: &str, secret: &str, vault: &str| {
            Registration::from_lookup(&|name| match name {
                "PRISM3D_PUBLIC_URL" => Some("https://workshop.example".to_string()),
                "PROJECT_MYMINIFACTORY_CLIENT_ID" => Some(id.to_string()),
                "PROJECT_MYMINIFACTORY_CLIENT_SECRET" => Some(secret.to_string()),
                "PROJECT_COMMUNITY_KEY" => Some(vault.to_string()),
                "PROJECT_DISCOVER_KEY" => Some(key.clone()),
                _ => None,
            })
        };
        assert!(registration("app", "fixture", &key).is_none());
        assert!(registration("app", "fixture", "malformed").is_none());
        assert!(registration("app:another", "fixture", &key).is_none());
        assert!(registration("app", "", &key).is_none());
    }
}
