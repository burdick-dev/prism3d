use std::io::Read;
use std::path::Path;

use aes_gcm::aead::{Aead, Payload};
use aes_gcm::{Aes256Gcm, KeyInit, Nonce};
use serde::{Deserialize, Serialize};

use super::Destination;

const DOMAIN: &str = "prism3d.project-storage.credentials.v1";
const NONCE_SIZE: usize = 12;

#[derive(Clone)]
pub(crate) struct StorageKey([u8; 32]);

#[derive(Serialize, Deserialize)]
pub(super) struct CredentialPair {
    pub access_key_id: String,
    pub secret_access_key: String,
}

impl CredentialPair {
    pub fn valid(&self) -> bool {
        valid_access_id(&self.access_key_id) && valid_secret(&self.secret_access_key)
    }
}

fn valid_access_id(value: &str) -> bool {
    (1..=512).contains(&value.len())
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

fn valid_secret(value: &str) -> bool {
    (1..=512).contains(&value.len()) && value.bytes().all(|b| b.is_ascii_graphic())
}

impl StorageKey {
    pub(crate) fn from_file(path: &Path) -> Option<Self> {
        let mut raw = String::new();
        std::fs::File::open(path)
            .ok()?
            .take(67)
            .read_to_string(&mut raw)
            .ok()?;
        let raw = raw
            .strip_suffix("\r\n")
            .or_else(|| raw.strip_suffix('\n'))
            .unwrap_or(&raw);
        let mut key = [0; 32];
        hex::decode_to_slice(raw, &mut key).ok()?;
        Some(Self(key))
    }

    pub(super) fn seal(&self, destination: &Destination, pair: &CredentialPair) -> Option<Vec<u8>> {
        let cipher = Aes256Gcm::new_from_slice(&self.0).ok()?;
        let mut raw = [0; NONCE_SIZE];
        getrandom::fill(&mut raw).ok()?;
        let nonce = <&Nonce<_>>::try_from(raw.as_slice()).ok()?;
        let plain = serde_json::to_vec(pair).ok()?;
        let ciphertext = cipher
            .encrypt(
                nonce,
                Payload {
                    msg: &plain,
                    aad: &destination.context(DOMAIN, "external"),
                },
            )
            .ok()?;
        Some([raw.as_slice(), &ciphertext].concat())
    }

    pub(super) fn open(&self, destination: &Destination, stored: &[u8]) -> Option<CredentialPair> {
        let (raw, ciphertext) = stored.split_at_checked(NONCE_SIZE)?;
        let nonce = <&Nonce<_>>::try_from(raw).ok()?;
        let cipher = Aes256Gcm::new_from_slice(&self.0).ok()?;
        let plain = cipher
            .decrypt(
                nonce,
                Payload {
                    msg: ciphertext,
                    aad: &destination.context(DOMAIN, "external"),
                },
            )
            .ok()?;
        serde_json::from_slice(&plain).ok()
    }
}
