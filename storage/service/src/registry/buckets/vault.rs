use aes_gcm::aead::{Aead, Payload};
use aes_gcm::{Aes256Gcm, KeyInit, Nonce};
use prism3d_contracts::storage::objects_v1::StorageError;

use crate::registry::store::Binding;

const DOMAIN: &[u8] = b"prism3d.storage.bucket-credentials.v1";
const NONCE_LEN: usize = 12;
const MAX_FIELD: usize = 512;

/// Credentials accepted only as Admin input. No public getter or `Debug`.
pub struct BucketCredentials {
    access: String,
    secret: String,
}

impl BucketCredentials {
    /// Validate the bounded pair before it can be sent to a provider.
    ///
    /// # Errors
    ///
    /// Refuses empty, non-graphic or overlong fields.
    pub fn new(access: String, secret: String) -> Result<Self, StorageError> {
        for field in [&access, &secret] {
            if !(1..=MAX_FIELD).contains(&field.len())
                || !field.bytes().all(|b| b.is_ascii_graphic())
            {
                return Err(StorageError::Conflict);
            }
        }
        Ok(Self { access, secret })
    }

    pub(super) fn pair(&self) -> (&str, &str) {
        (&self.access, &self.secret)
    }
}

pub(super) struct Vault(Aes256Gcm);

impl Vault {
    pub(super) fn new(key: [u8; 32]) -> Self {
        Self(Aes256Gcm::new((&key).into()))
    }

    pub(super) fn seal(
        &self,
        binding: &Binding,
        credentials: &BucketCredentials,
    ) -> Result<Vec<u8>, StorageError> {
        let mut nonce = [0; NONCE_LEN];
        if getrandom::fill(&mut nonce).is_err() {
            return Err(StorageError::Unavailable);
        }
        let plaintext = serde_json::to_vec(&credentials.pair()).map_err(|error| {
            tracing::warn!(%error, "cannot encode bucket credentials");
            StorageError::Unavailable
        })?;
        match self.0.encrypt(
            (&nonce).into(),
            Payload {
                msg: &plaintext,
                aad: &context(binding)?,
            },
        ) {
            Ok(ciphertext) => Ok([nonce.as_slice(), &ciphertext].concat()),
            Err(_) => Err(StorageError::Unavailable),
        }
    }

    pub(super) fn open(&self, binding: &Binding) -> Result<BucketCredentials, StorageError> {
        let (nonce, ciphertext) = binding
            .bucket_credentials
            .as_deref()
            .and_then(|envelope| envelope.split_at_checked(NONCE_LEN))
            .ok_or(StorageError::Uncertain)?;
        let nonce = <&Nonce<_>>::try_from(nonce).map_err(crate::registry::writes::uncertain)?;
        let result = self.0.decrypt(
            nonce,
            Payload {
                msg: ciphertext,
                aad: &context(binding)?,
            },
        );
        let Ok(plaintext) = result else {
            return Err(StorageError::Unavailable);
        };
        let Ok((access, secret)) = serde_json::from_slice(&plaintext) else {
            return Err(StorageError::Uncertain);
        };
        BucketCredentials::new(access, secret)
    }
}

fn context(binding: &Binding) -> Result<Vec<u8>, StorageError> {
    let address = binding
        .bucket_binding
        .as_deref()
        .ok_or(StorageError::Uncertain)?;
    Ok([
        DOMAIN,
        binding.id.as_bytes(),
        binding.marker.as_bytes(),
        address,
    ]
    .concat())
}
