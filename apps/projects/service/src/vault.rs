//! Encrypt a credential for one profile and one purpose. Community accounts
//! and hosted search use distinct deployment keys and purpose identifiers.

use aes_gcm::Aes256Gcm;
use aes_gcm::KeyInit;
use aes_gcm::Nonce;
use aes_gcm::aead::Aead;
use aes_gcm::aead::Payload;
use base64::{Engine, engine::general_purpose::STANDARD};
use uuid::Uuid;

#[derive(Clone)]
pub struct Vault(pub [u8; 32]);

const NONCE_SIZE: usize = 12;

impl Vault {
    pub fn from_base64(encoded: &str) -> Option<Self> {
        Some(Self(STANDARD.decode(encoded).ok()?.try_into().ok()?))
    }

    pub fn seal(&self, profile: Uuid, provider: &str, key: &str) -> Option<Vec<u8>> {
        let cipher = Aes256Gcm::new_from_slice(&self.0).ok()?;
        let mut raw = [0; NONCE_SIZE];
        getrandom::fill(&mut raw).ok()?;
        let nonce = <&Nonce<_>>::try_from(raw.as_slice()).ok()?;
        let aad = [profile.as_bytes().as_slice(), provider.as_bytes()].concat();
        let ciphertext = cipher
            .encrypt(
                nonce,
                Payload {
                    msg: key.as_bytes(),
                    aad: &aad,
                },
            )
            .ok()?;
        Some([raw.as_slice(), &ciphertext].concat())
    }

    pub fn open(&self, profile: Uuid, provider: &str, stored: &[u8]) -> Option<String> {
        let (raw, ciphertext) = stored.split_at_checked(NONCE_SIZE)?;
        let nonce = <&Nonce<_>>::try_from(raw).ok()?;
        let cipher = Aes256Gcm::new_from_slice(&self.0).ok()?;
        let aad = [profile.as_bytes().as_slice(), provider.as_bytes()].concat();
        let plain = cipher
            .decrypt(
                nonce,
                Payload {
                    msg: ciphertext,
                    aad: &aad,
                },
            )
            .ok()?;
        String::from_utf8(plain).ok()
    }
}
