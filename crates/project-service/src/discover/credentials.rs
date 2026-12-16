//! Encrypt a search key for one profile and one provider.

use aes_gcm::Aes256Gcm;
use aes_gcm::KeyInit;
use aes_gcm::Nonce;
use aes_gcm::aead::Aead;
use aes_gcm::aead::Payload;
use uuid::Uuid;

#[derive(Clone)]
pub struct Vault(pub [u8; 32]);

const NONCE_SIZE: usize = 12;

impl Vault {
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

pub fn valid_key(value: &str) -> bool {
    !value.is_empty() && value.len() <= 512 && value.bytes().all(|b| b.is_ascii_graphic())
}
