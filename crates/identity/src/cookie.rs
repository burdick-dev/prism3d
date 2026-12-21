//! Each host validates its own deployment key before accepting requests.

use aes_gcm::Aes256Gcm;
use aes_gcm::KeyInit;
use aes_gcm::aead::Aead;
use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use serde::Deserialize;
use serde::Serialize;
use uuid::Uuid;

pub(crate) const SESSION_SECONDS: u64 = 14 * 24 * 60 * 60;
pub(crate) const LOGIN_SECONDS: u64 = 5 * 60;

pub type SessionKey = [u8; 32];

/// Existing installations may supply more than 32 bytes. Keep the same first
/// 32 bytes used to seal their current sessions.
pub fn decode_key(value: &str) -> Option<SessionKey> {
    let bytes = STANDARD.decode(value.trim()).ok()?;
    bytes.get(..32)?.try_into().ok()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Session {
    pub way: Way,
    pub profile_id: Uuid,
    pub version: i64,
    pub exp: u64,
}

impl Session {
    /// Seal this session without resetting its original expiry.
    pub fn sealed(&self, key: &SessionKey) -> String {
        seal(key, self)
    }

    pub fn expired(&self) -> bool {
        self.exp <= now()
    }

    pub fn recent(&self) -> bool {
        self.exp > now() + SESSION_SECONDS - LOGIN_SECONDS
    }
}

/// How a session signed in. It lasts while that way in does: the passkey is still on the profile,
/// or the provider is still enabled.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Way {
    Passkey(Uuid),
    Linked { provider: Uuid, link: Uuid },
}

/// A code someone entered to make their profile, and the name they chose.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Join {
    pub code: Uuid,
    pub name: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct LoginState {
    pub provider_id: Uuid,
    pub verifier: String,
    pub nonce: String,
    pub next: String,
    pub bind: String,
    pub join: Option<Join>,
    exp: u64,
}

/// A session signed in through a provider.
pub fn session_cookie(
    key: &SessionKey,
    provider: Uuid,
    link: Uuid,
    profile_id: Uuid,
    version: i64,
) -> String {
    way_cookie(key, Way::Linked { provider, link }, profile_id, version)
}

pub fn way_cookie(key: &SessionKey, way: Way, profile_id: Uuid, version: i64) -> String {
    let session = Session {
        way,
        profile_id,
        version,
        exp: now() + SESSION_SECONDS,
    };
    session.sealed(key)
}

/// Checks the sealed value and expiry. The host must still validate the profile,
/// sign-in method and session version against its own records.
pub fn open_session(key: &SessionKey, value: &str) -> Option<Session> {
    let session: Session = open(key, value)?;
    if session.expired() {
        return None;
    }
    Some(session)
}

impl LoginState {
    /// A login that ends five minutes from now.
    pub fn new(
        provider_id: Uuid,
        verifier: &str,
        nonce: &str,
        next: &str,
        bind: &str,
        join: Option<Join>,
    ) -> Self {
        LoginState {
            provider_id,
            verifier: verifier.to_string(),
            nonce: nonce.to_string(),
            next: next.to_string(),
            bind: bind.to_string(),
            join,
            exp: now() + LOGIN_SECONDS,
        }
    }
}

pub fn login_state(key: &SessionKey, state: &LoginState) -> String {
    seal(key, state)
}

pub fn open_login_state(key: &SessionKey, value: &str) -> Option<LoginState> {
    let state: LoginState = open(key, value)?;
    if state.exp <= now() {
        return None;
    }
    Some(state)
}

#[derive(Serialize, Deserialize)]
struct Brief<T> {
    value: T,
    exp: u64,
}

/// Seals `value` for five minutes, such as a passkey ceremony between its two requests.
pub fn seal_brief<T: Serialize>(key: &SessionKey, value: T) -> String {
    seal(
        key,
        &Brief {
            value,
            exp: now() + LOGIN_SECONDS,
        },
    )
}

pub fn open_brief<T: for<'a> Deserialize<'a>>(key: &SessionKey, sealed: &str) -> Option<T> {
    let brief: Brief<T> = open(key, sealed)?;
    (brief.exp > now()).then_some(brief.value)
}

pub fn random_token() -> String {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).expect("operating system random");
    URL_SAFE_NO_PAD.encode(bytes)
}

pub fn code_challenge(verifier: &str) -> String {
    use sha2::Digest;
    URL_SAFE_NO_PAD.encode(sha2::Sha256::digest(verifier.as_bytes()))
}

/// A post-login path on this origin. Anything else becomes the workshop root.
pub fn safe_next(value: Option<&str>) -> String {
    let Some(value) = value else {
        return "/".to_string();
    };
    let safe = value.starts_with('/')
        && !value.starts_with("//")
        && !value.starts_with("/login")
        && !value.contains(['\\', '\u{007f}'])
        && !value.chars().any(|character| character.is_control());
    if safe {
        value.to_string()
    } else {
        "/".to_string()
    }
}

fn seal<T: Serialize>(key: &SessionKey, value: &T) -> String {
    let payload = serde_json::to_vec(value).expect("session payload");
    let cipher = Aes256Gcm::new(key.into());
    let mut nonce = [0u8; 12];
    getrandom::fill(&mut nonce).expect("operating system random");
    let nonce = <&aes_gcm::Nonce<_>>::try_from(nonce.as_slice()).expect("12-byte nonce");
    let ciphertext = cipher.encrypt(nonce, payload.as_ref()).expect("encrypt");
    let mut packed = nonce.to_vec();
    packed.extend(ciphertext);
    URL_SAFE_NO_PAD.encode(packed)
}

fn open<T: for<'a> Deserialize<'a>>(key: &SessionKey, value: &str) -> Option<T> {
    let packed = URL_SAFE_NO_PAD.decode(value).ok()?;
    if packed.len() < 12 {
        return None;
    }
    let (nonce, ciphertext) = packed.split_at(12);
    let nonce = <&aes_gcm::Nonce<_>>::try_from(nonce).ok()?;
    let cipher = Aes256Gcm::new(key.into());
    let payload = cipher.decrypt(nonce, ciphertext).ok()?;
    serde_json::from_slice(&payload).ok()
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::LoginState;
    use super::code_challenge;
    use super::login_state;
    use super::open_login_state;
    use super::open_session;
    use super::random_token;
    use super::safe_next;
    use super::session_cookie;
    use uuid::Uuid;

    fn new_key() -> [u8; 32] {
        let mut key = [0; 32];
        getrandom::fill(&mut key).expect("generate a disposable session key");
        key
    }

    #[test]
    fn session_round_trip_names_its_profile() {
        let profile = Uuid::from_u128(7);
        let key = new_key();
        let cookie = session_cookie(&key, Uuid::nil(), Uuid::new_v4(), profile, 0);
        let session = open_session(&key, &cookie).expect("session");
        assert_eq!(session.profile_id, profile);
    }

    #[test]
    fn a_session_from_another_key_is_rejected() {
        let cookie = session_cookie(&new_key(), Uuid::nil(), Uuid::new_v4(), Uuid::nil(), 0);
        assert!(open_session(&new_key(), &cookie).is_none());
    }

    #[test]
    fn truncated_and_malformed_session_cookies_are_rejected() {
        let key = new_key();
        for value in ["", "YQ", "not valid base64"] {
            assert!(open_session(&key, value).is_none());
        }
    }

    #[test]
    fn existing_passkey_sessions_keep_the_credential_and_grant_version() {
        let key = new_key();
        let credential = Uuid::new_v4();
        let profile = Uuid::new_v4();
        let previous = serde_json::json!({
            "way": { "Passkey": credential },
            "profile_id": profile,
            "version": 8,
            "exp": super::now() + 300,
        });
        let session = open_session(&key, &super::seal(&key, &previous)).unwrap();
        assert_eq!(session.way, super::Way::Passkey(credential));
        assert_eq!(session.profile_id, profile);
        assert_eq!(session.version, 8);
    }

    #[test]
    fn a_host_key_needs_at_least_32_bytes_and_uses_only_the_first_32() {
        use super::{STANDARD, decode_key};
        use base64::Engine;

        let key = new_key();
        let mut long = key.to_vec();
        long.push(1);
        assert!(decode_key("not base64").is_none());
        assert!(decode_key(&STANDARD.encode(&key[..31])).is_none());
        assert_eq!(decode_key(&STANDARD.encode(key)), Some(key));
        assert_eq!(
            decode_key(&format!("{}\n", STANDARD.encode(long))),
            Some(key)
        );
    }

    #[test]
    fn sealing_the_same_payload_twice_uses_fresh_nonces() {
        use super::URL_SAFE_NO_PAD;
        use base64::Engine;

        let key = new_key();
        let seal = || URL_SAFE_NO_PAD.decode(super::seal(&key, &"same")).unwrap();
        assert_ne!(&seal()[..12], &seal()[..12]);
    }

    #[test]
    fn an_old_session_is_not_fresh_proof_for_recovery() {
        let key = new_key();
        let cookie = session_cookie(&key, Uuid::nil(), Uuid::new_v4(), Uuid::new_v4(), 0);
        let mut session = open_session(&key, &cookie).unwrap();
        assert!(session.recent());
        session.exp -= super::LOGIN_SECONDS;
        assert!(!session.recent());
        session.exp = 0;
        assert!(open_session(&key, &super::seal(&key, &session)).is_none());
    }

    #[test]
    fn tampered_session_is_rejected() {
        let key = new_key();
        let cookie = session_cookie(&key, Uuid::nil(), Uuid::new_v4(), Uuid::nil(), 0);
        let mut chars: Vec<u8> = cookie.into_bytes();
        chars[0] ^= 0x1;
        let tampered = String::from_utf8_lossy(&chars);
        assert!(open_session(&key, &tampered).is_none());
    }

    #[test]
    fn login_state_round_trips_the_verifier() {
        let verifier = "pkce-verifier-not-in-the-url";
        let nonce = random_token();
        let state = LoginState::new(Uuid::nil(), verifier, &nonce, "/printers", "bind", None);
        let key = new_key();
        let sealed = login_state(&key, &state);
        assert!(!sealed.contains(verifier));
        let mut state = open_login_state(&key, &sealed).expect("state");
        assert_eq!(state.verifier, verifier);
        assert_eq!(state.next, "/printers");
        state.exp = 0;
        assert!(open_login_state(&key, &login_state(&key, &state)).is_none());
    }

    #[test]
    fn a_passkey_ceremony_only_opens_on_its_host_before_expiry() {
        let key = new_key();
        let sealed = super::seal_brief(&key, "ceremony");
        let open = |key: &super::SessionKey, value| super::open_brief::<String>(key, value);
        assert_eq!(open(&key, &sealed).as_deref(), Some("ceremony"));
        assert!(open(&new_key(), &sealed).is_none());
        let expired = serde_json::json!({ "value": "ceremony", "exp": 0 });
        let sealed = super::seal(&key, &expired);
        assert!(open(&key, &sealed).is_none());
    }

    #[test]
    fn next_url_stays_on_this_site() {
        assert_eq!(safe_next(Some("/printers")), "/printers");
        assert_eq!(safe_next(Some("//evil.example")), "/");
        assert_eq!(safe_next(Some("https://evil.example")), "/");
        assert_eq!(safe_next(Some("/login/callback")), "/");
        assert_eq!(safe_next(Some("/\\evil.example")), "/");
        assert_eq!(safe_next(Some("/printers\n")), "/");
        assert_eq!(safe_next(None), "/");
    }

    #[test]
    fn challenge_is_not_the_verifier() {
        let verifier = "verifier-value";
        assert_ne!(code_challenge(verifier), verifier);
    }
}
