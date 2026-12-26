use aes_gcm::aead::{Aead, Payload};
use aes_gcm::{Aes256Gcm, KeyInit};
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
        let (access, secret) = credentials.pair();
        // Validated graphic ASCII fields cannot contain the separator.
        let plaintext = [access.as_bytes(), &[0], secret.as_bytes()].concat();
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
            .and_then(|envelope| envelope.split_first_chunk::<NONCE_LEN>())
            .ok_or(StorageError::Uncertain)?;
        let result = self.0.decrypt(
            nonce.into(),
            Payload {
                msg: ciphertext,
                aad: &context(binding)?,
            },
        );
        let Ok(plaintext) = result else {
            return Err(StorageError::Unavailable);
        };
        decode(&plaintext)
    }
}

fn decode(plaintext: &[u8]) -> Result<BucketCredentials, StorageError> {
    let Ok(pair) = std::str::from_utf8(plaintext) else {
        return Err(StorageError::Uncertain);
    };
    if let Some((access, secret)) = pair.split_once('\0') {
        BucketCredentials::new(access.to_owned(), secret.to_owned())
    } else {
        Err(StorageError::Uncertain)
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

#[cfg(test)]
mod tests {
    use uuid::Uuid;

    use super::*;

    fn binding() -> Binding {
        Binding {
            id: Uuid::new_v4(),
            name: "Dedicated".into(),
            revision: Uuid::new_v4(),
            root_key: "approved".into(),
            marker: Uuid::new_v4(),
            bucket_binding: Some(vec![0; 32]),
            bucket_credentials: None,
            bucket_ready: true,
            limits: Default::default(),
        }
    }

    #[test]
    fn credential_envelopes_follow_the_exact_binding_and_external_key_not_the_label() {
        let vault = Vault::new([7; 32]);
        let mut binding = binding();
        let credentials =
            BucketCredentials::new("fixture-key".into(), "fixture-secret".into()).unwrap();
        let encoded = vault.seal(&binding, &credentials).unwrap();
        for value in [credentials.pair().0, credentials.pair().1] {
            assert!(
                !encoded
                    .windows(value.len())
                    .any(|chunk| chunk == value.as_bytes())
            );
        }
        assert_ne!(encoded, vault.seal(&binding, &credentials).unwrap());
        binding.bucket_credentials = Some(encoded);
        binding.name = "Renamed".into();
        binding.revision = Uuid::new_v4();
        assert_eq!(vault.open(&binding).unwrap().pair(), credentials.pair());
        assert_eq!(
            Vault::new([12; 32]).open(&binding).err(),
            Some(StorageError::Unavailable)
        );
        binding.marker = Uuid::new_v4();
        assert_eq!(vault.open(&binding).err(), Some(StorageError::Unavailable));
    }

    #[test]
    fn malformed_credentials_and_an_incomplete_envelope_are_never_accepted() {
        let vault = Vault::new([7; 32]);
        let mut binding = binding();
        assert_eq!(
            BucketCredentials::new("".into(), "nonempty".into()).err(),
            Some(StorageError::Conflict)
        );
        assert_eq!(
            BucketCredentials::new("nonempty".into(), "line\nbreak".into()).err(),
            Some(StorageError::Conflict)
        );
        assert_eq!(
            decode(&[0xff, 0, b'a']).err(),
            Some(StorageError::Uncertain)
        );
        assert_eq!(decode(b"no-separator").err(), Some(StorageError::Uncertain));
        assert_eq!(
            decode(b"too\0many\0fields").err(),
            Some(StorageError::Conflict)
        );
        binding.bucket_credentials = Some(vec![0; NONCE_LEN - 1]);
        assert_eq!(vault.open(&binding).err(), Some(StorageError::Uncertain));
        binding.bucket_credentials = Some(vec![0; NONCE_LEN + 16]);
        assert_eq!(vault.open(&binding).err(), Some(StorageError::Unavailable));
        binding.bucket_binding = None;
        assert_eq!(vault.open(&binding).err(), Some(StorageError::Uncertain));
    }
}
