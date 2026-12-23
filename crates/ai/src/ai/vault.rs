//! Sealing an AI provider's key with the deployment's settings key, kept outside the database
//! (ADR 0027), as the project service seals storage credentials. A sealed key opens only for the
//! provider it was sealed for, of the kind it was added as.

use std::env::VarError;
use std::io::Read;
use std::path::Path;

use aes_gcm::Aes256Gcm;
use aes_gcm::KeyInit;
use aes_gcm::Nonce;
use aes_gcm::aead::Aead;
use aes_gcm::aead::Payload;

use uuid::Uuid;

use super::provider::Kind;

const DOMAIN: &str = "prism3d.ai-provider.key.v1";
const NONCE_SIZE: usize = 12;
/// What the check value seals, and is bound to.
const CHECK: &str = "prism3d.settings-key.check.v1";

/// The deployment's key for settings it keeps secret, 32 bytes.
#[derive(Clone)]
pub struct SettingsKey([u8; 32]);

impl std::fmt::Debug for SettingsKey {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("SettingsKey(..)")
    }
}

impl SettingsKey {
    /// The key in the file a deployment names, which must hold one. Without a file, no key.
    pub fn configured(var: Result<String, VarError>) -> Result<Option<Self>, String> {
        let path = match var {
            Ok(path) => path,
            Err(VarError::NotPresent) => {
                tracing::warn!(
                    "PRISM3D_SETTINGS_KEY_FILE is not set: provider credentials cannot be saved"
                );
                return Ok(None);
            }
            Err(VarError::NotUnicode(_)) => {
                return Err("PRISM3D_SETTINGS_KEY_FILE must be valid Unicode".to_string());
            }
        };
        Self::from_file(Path::new(&path))
            .map(Some)
            .ok_or_else(|| "PRISM3D_SETTINGS_KEY_FILE must hold 64 hex digits".to_string())
    }

    /// The key a file holds as 64 hex digits, with or without a line ending.
    pub fn from_file(path: &Path) -> Option<Self> {
        let mut raw = String::new();
        std::fs::File::open(path)
            .ok()?
            .take(67)
            .read_to_string(&mut raw)
            .ok()?;
        // 64 digits and at most one line ending; anything more is refused.
        let digits = raw.strip_suffix("\r\n").or_else(|| raw.strip_suffix('\n'));
        Self::from_hex(digits.unwrap_or(&raw))
    }

    pub fn from_hex(raw: &str) -> Option<Self> {
        (raw.len() == 64 && raw.bytes().all(|byte| byte.is_ascii_hexdigit())).then_some(())?;
        let bytes: Vec<u8> = (0..32)
            .map(|at| u8::from_str_radix(raw.get(at * 2..at * 2 + 2)?, 16).ok())
            .collect::<Option<_>>()?;
        bytes.try_into().ok().map(Self)
    }

    /// `key` sealed for the connection `bound`.
    pub fn seal(&self, bound: Bound, key: &str) -> Option<Vec<u8>> {
        self.seal_bytes(&bound.context(), key.as_bytes())
    }

    /// The key sealed for the connection `bound`, or none when it was sealed for another.
    pub fn open(&self, bound: Bound, stored: &[u8]) -> Option<String> {
        String::from_utf8(self.open_bytes(&bound.context(), stored)?).ok()
    }

    /// A value only this settings key opens, kept to tell, at a later start, whether the key is
    /// still the one saved keys were sealed with.
    pub fn seal_check(&self) -> Option<Vec<u8>> {
        self.seal_bytes(CHECK.as_bytes(), CHECK.as_bytes())
    }

    pub fn opens_check(&self, stored: &[u8]) -> bool {
        self.open_bytes(CHECK.as_bytes(), stored).as_deref() == Some(CHECK.as_bytes())
    }

    pub fn seal_bytes(&self, aad: &[u8], msg: &[u8]) -> Option<Vec<u8>> {
        let cipher = Aes256Gcm::new_from_slice(&self.0).ok()?;
        let mut raw = [0; NONCE_SIZE];
        getrandom::fill(&mut raw).ok()?;
        let nonce = <&Nonce<_>>::try_from(raw.as_slice()).ok()?;
        let sealed = cipher.encrypt(nonce, Payload { msg, aad }).ok()?;
        Some([raw.as_slice(), &sealed].concat())
    }

    pub fn open_bytes(&self, aad: &[u8], stored: &[u8]) -> Option<Vec<u8>> {
        let (raw, msg) = stored.split_at_checked(NONCE_SIZE)?;
        let nonce = <&Nonce<_>>::try_from(raw).ok()?;
        let cipher = Aes256Gcm::new_from_slice(&self.0).ok()?;
        cipher.decrypt(nonce, Payload { msg, aad }).ok()
    }
}

/// What a sealed key is bound to: the connection `id` of `kind`, and the profile that owns it, so
/// a sealed value copied to another connection or another profile's does not open.
#[derive(Debug, Clone, Copy)]
pub struct Bound {
    pub id: Uuid,
    pub owner: Option<Uuid>,
    pub kind: Kind,
}

impl Bound {
    fn context(self) -> Vec<u8> {
        let Self { id, owner, kind } = self;
        let kind = serde_json::to_string(&kind).unwrap_or_default();
        let owner = owner.map_or_else(|| "workshop".to_string(), |owner| owner.to_string());
        format!("{DOMAIN}|provider:{id}|owner:{owner}|{kind}").into_bytes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key() -> SettingsKey {
        SettingsKey::from_hex(&"ab".repeat(32)).expect("a key")
    }

    fn bound(id: u128, owner: Option<u128>, kind: Kind) -> Bound {
        Bound {
            id: Uuid::from_u128(id),
            owner: owner.map(Uuid::from_u128),
            kind,
        }
    }

    #[test]
    fn a_sealed_key_does_not_hold_the_secret_in_the_clear() {
        let sealed = key()
            .seal(bound(1, Some(10), Kind::Anthropic), "sk-ant-1")
            .expect("sealed");
        let stored = String::from_utf8_lossy(&sealed);
        assert!(!stored.contains("sk-ant-1")); // allow-text-assert: the secret is absent from what is stored
    }

    #[test]
    fn a_sealed_key_opens_only_where_it_was_sealed() {
        let ada = bound(1, Some(10), Kind::Anthropic);
        let sealed = key().seal(ada, "sk-ant-1").expect("sealed");
        assert_eq!(key().open(ada, &sealed).as_deref(), Some("sk-ant-1"));
        let others = [
            bound(2, Some(10), Kind::Anthropic),
            bound(1, Some(10), Kind::Openai),
            bound(1, Some(11), Kind::Anthropic),
            bound(1, None, Kind::Anthropic),
        ];
        for other in others {
            assert_eq!(key().open(other, &sealed), None);
        }
        let other = SettingsKey::from_hex(&"cd".repeat(32)).expect("a key");
        assert_eq!(other.open(ada, &sealed), None);
    }

    #[test]
    fn a_settings_key_never_shows_itself() {
        assert_eq!(format!("{:?}", key()), "SettingsKey(..)");
    }

    #[test]
    fn the_check_value_opens_only_with_its_own_key() {
        let check = key().seal_check().expect("sealed");
        assert!(key().opens_check(&check));
        let other = SettingsKey::from_hex(&"cd".repeat(32)).expect("a key");
        assert!(!other.opens_check(&check));
        let sealed = key()
            .seal(bound(1, Some(10), Kind::Openai), "k")
            .expect("sealed");
        assert!(!key().opens_check(&sealed));
        assert!(!key().opens_check(b"short"));
    }

    #[test]
    fn a_key_file_holds_64_hex_digits() {
        assert!(SettingsKey::from_hex(&"ab".repeat(32)).is_some());
        assert!(SettingsKey::from_hex(&"ab".repeat(31)).is_none());
        assert!(SettingsKey::from_hex(&"zz".repeat(32)).is_none());
        assert!(SettingsKey::from_hex(&"+f".repeat(32)).is_none());
        let dir = std::env::temp_dir().join(format!("prism3d-key-{}", Uuid::new_v4()));
        std::fs::write(&dir, format!("{}\n", "0f".repeat(32))).expect("write");
        assert!(SettingsKey::from_file(&dir).is_some());
        std::fs::write(&dir, format!("{}\r\n", "0f".repeat(32))).expect("write");
        assert!(SettingsKey::from_file(&dir).is_some());
        std::fs::write(&dir, format!("{}\n\n\njunk", "0f".repeat(32))).expect("write");
        assert!(SettingsKey::from_file(&dir).is_none());
        std::fs::write(&dir, format!("{}\n\n", "0f".repeat(32))).expect("write");
        assert!(SettingsKey::from_file(&dir).is_none());
        std::fs::write(&dir, format!("{}\n", "0f".repeat(32))).expect("write");
        let named = dir.to_str().expect("a path in UTF-8");
        let set = || Ok(named.to_string());
        assert!(matches!(SettingsKey::configured(set()), Ok(Some(_))));
        std::fs::remove_file(&dir).expect("remove");
        assert!(SettingsKey::from_file(&dir).is_none());
        assert!(SettingsKey::configured(set()).is_err());
        assert!(matches!(
            SettingsKey::configured(Err(VarError::NotPresent)),
            Ok(None)
        ));
        let garbled = Err(VarError::NotUnicode("k".into()));
        assert!(SettingsKey::configured(garbled).is_err());
    }
}
