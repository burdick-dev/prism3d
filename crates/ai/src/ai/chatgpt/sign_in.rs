//! Sign in with ChatGPT, as OpenAI's open-source route describes it: the browser approves Prism3D at
//! ChatGPT, which sends it to an address on the person's own computer. Prism3D runs on a server, so
//! that page doesn't load; the person pastes its address back, and the server finishes from it.

use serde::Deserialize;
use sqlx::types::chrono::DateTime;
use sqlx::types::chrono::Utc;
use url::Url;
use uuid::Uuid;

use crate::error::ApiError;
use crate::sign_in::code_challenge;
use crate::sign_in::random_token;

/// Where ChatGPT sends the browser. OpenAI allows only this host and path; only the port may vary.
pub const REDIRECT_URI: &str = "http://127.0.0.1:1455/auth/callback";

/// What Prism3D asks for: a sign-in that lasts, and use of the person's ChatGPT plan.
const SCOPE: &str = "openid profile email offline_access resource.invoke chatgpt.tokens.use.direct";

/// The scope a plan that lets other apps use it grants.
pub const PLAN_SCOPE: &str = "chatgpt.tokens.use.direct";

/// The API the sign-in is for.
pub const RESOURCE: &str = "https://api.openai.com/v1";

/// The client id a server names until OpenAI issues it its own, at its first sign-in.
const FIRST_CLIENT: &str = "dynamic_agent_client";

/// The name ChatGPT shows when it asks the person to approve Prism3D.
const AGENT_NAME: &str = "Prism3D";

/// This server as OpenAI knows it.
pub struct Host {
    pub host_id: Uuid,
    pub client_id: Option<String>,
}

/// The ChatGPT connection a sign-in again replaces, as the person saw it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Replacing {
    pub id: Uuid,
    pub revision: DateTime<Utc>,
}

/// A sign-in started and not yet finished.
pub struct Pending {
    pub state: String,
    pub verifier: String,
    pub nonce: String,
    pub client_id: Option<String>,
    /// The connection it replaces; none when it connects ChatGPT where none is.
    pub replaces: Option<Replacing>,
}

impl Pending {
    pub fn new(host: &Host, replaces: Option<Replacing>) -> Self {
        Self {
            state: random_token(),
            verifier: random_token(),
            nonce: random_token(),
            client_id: host.client_id.clone(),
            replaces,
        }
    }
}

/// The address that opens ChatGPT's sign-in for `pending`, at OpenAI's accounts service `auth`.
pub fn authorize_url(auth: &str, host: &Host, pending: &Pending) -> Option<String> {
    let host_id = format!("urn:uuid:{}", host.host_id);
    let challenge = code_challenge(&pending.verifier);
    let mut pairs = vec![
        (
            "client_id",
            pending.client_id.as_deref().unwrap_or(FIRST_CLIENT),
        ),
        ("ext_agent_host_id", &host_id),
        ("response_type", "code"),
        ("redirect_uri", REDIRECT_URI),
        ("scope", SCOPE),
        ("resource", RESOURCE),
        ("state", &pending.state),
        ("nonce", &pending.nonce),
        ("code_challenge", &challenge),
        ("code_challenge_method", "S256"),
    ];
    if pending.client_id.is_none() {
        pairs.push(("agent_name_hint", AGENT_NAME));
    }
    let base = format!("{auth}/api/accounts/authorize");
    Url::parse_with_params(&base, &pairs).ok().map(String::from)
}

/// What the pasted address brings back.
#[derive(Debug, PartialEq, Eq)]
pub struct Callback {
    pub code: String,
    pub state: String,
    pub client_id: Option<String>,
}

/// Why a sign-in did not finish. Nothing is saved after any of these.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// The pasted text is not the address ChatGPT sent the browser to.
    WrongAddress,
    /// The sign-in expired, or was already finished.
    Expired,
    /// The person declined, or ChatGPT refused the sign-in.
    Refused,
}

impl Refusal {
    pub fn code(self) -> &'static str {
        match self {
            Self::WrongAddress => "wrong_address",
            Self::Expired => "sign_in_expired",
            Self::Refused => "sign_in_refused",
        }
    }

    pub fn message(self) -> &'static str {
        match self {
            Self::WrongAddress => {
                "That isn't the address ChatGPT sent you to. Copy the whole address from the page \
                 that didn't load."
            }
            Self::Expired => "This sign-in expired or was already used. Open sign-in again.",
            Self::Refused => "ChatGPT refused the sign-in.",
        }
    }

    /// A wrong address is the person's to fix; the others are ChatGPT's answer.
    pub fn error(self) -> ApiError {
        match self {
            Self::WrongAddress => ApiError::CodedRefusal {
                code: self.code(),
                reason: self.message(),
            },
            other => ApiError::Upstream {
                code: other.code(),
                reason: other.message(),
            },
        }
    }
}

/// The code and state in the address the person pasted. A sign-in the person declined is refused.
pub fn callback(pasted: &str) -> Result<Callback, Refusal> {
    let url = Url::parse(pasted.trim()).map_err(|_not_an_address| Refusal::WrongAddress)?;
    let found = |name: &str| {
        url.query_pairs()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.into_owned())
    };
    if found("error").is_some() {
        return Err(Refusal::Refused);
    }
    match (found("code"), found("state")) {
        (Some(code), Some(state)) => Ok(Callback {
            code,
            state,
            client_id: found("client_id"),
        }),
        _ => Err(Refusal::WrongAddress),
    }
}

/// The client id the sign-in finishes as: the one this server was issued, which a reauthorization
/// may leave out of the address, or the one the first sign-in issues.
pub fn client_id(pending: &Pending, callback: &Callback) -> Result<String, Refusal> {
    let named = callback.client_id.as_ref();
    let issued = pending
        .client_id
        .as_ref()
        .or(named)
        .ok_or(Refusal::WrongAddress)?;
    match named.is_some_and(|named| named != issued) {
        true => Err(Refusal::Refused),
        false => Ok(issued.clone()),
    }
}

#[cfg(test)]
mod tests;
