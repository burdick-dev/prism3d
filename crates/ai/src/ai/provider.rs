//! What a saved AI provider is, and the rules a form must meet before it is saved (ADR 0027). No
//! request reaches a provider from here.

use std::net::IpAddr;

use serde::Deserialize;
use serde::Serialize;
use sqlx::types::chrono::DateTime;
use sqlx::types::chrono::Utc;
use url::Host;
use url::Url;

/// The longest key kept.
const MOST_KEY: usize = 1000;

/// A provider Prism3D reaches: one of the native APIs, or any OpenAI-compatible address.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "text", rename_all = "snake_case")]
pub enum Kind {
    Anthropic,
    Openai,
    Gemini,
    Xai,
    /// A ChatGPT plan, connected by signing in with ChatGPT rather than with a key.
    Chatgpt,
    OpenaiCompatible,
}

impl Kind {
    /// Every kind this version knows, as the database names them. Reads keep to these, so a kind a
    /// newer Prism3D adds is passed over here rather than failing the whole list mid-upgrade.
    pub const KNOWN: [&'static str; 6] = [
        Self::Anthropic.stored_name(),
        Self::Openai.stored_name(),
        Self::Gemini.stored_name(),
        Self::Xai.stored_name(),
        Self::Chatgpt.stored_name(),
        Self::OpenaiCompatible.stored_name(),
    ];

    pub(super) const fn stored_name(self) -> &'static str {
        match self {
            Self::Anthropic => "anthropic",
            Self::Openai => "openai",
            Self::Gemini => "gemini",
            Self::Xai => "xai",
            Self::Chatgpt => "chatgpt",
            Self::OpenaiCompatible => "openai_compatible",
        }
    }

    /// Native providers have their own address and always need a key.
    pub fn native(self) -> bool {
        self != Self::OpenaiCompatible
    }

    /// ChatGPT is connected by signing in, never with a key a form sends.
    pub fn signs_in(self) -> bool {
        self == Self::Chatgpt
    }
}

/// The form that connects a provider. Its kind is chosen here and never changes.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Form {
    pub kind: Kind,
    #[serde(default)]
    pub address: Option<String>,
    #[serde(default)]
    pub confirmed_host: Option<String>,
    #[serde(default)]
    pub key: Option<String>,
}

/// The form that edits a provider: its kind stays. A key left out keeps the saved one while the
/// address stays.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Edit {
    #[serde(default)]
    pub address: Option<String>,
    /// The host the person confirmed for an address on their network, as the address names it:
    /// with its port when it has one, such as `ollama:11434`.
    #[serde(default)]
    pub confirmed_host: Option<String>,
    /// A new key. The saved one is never sent back, so the form sends one only to replace it.
    #[serde(default)]
    pub key: Option<String>,
    /// The provider's `updated_at` as the form read it. An edit made from an older read is
    /// refused, so it never undoes a change it did not see.
    pub revision: DateTime<Utc>,
}

/// An address that met the rules: where requests go, and the host confirmed for it, if it is on
/// the person's network.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Address {
    pub url: String,
    pub host: String,
    pub confirmed: Option<String>,
}

/// Why a form was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    Key,
    KeyNeeded,
    AddressNeeded,
    NoAddress,
    Address,
    Parts,
    PlainHttp,
    /// An address on the person's network that they have not confirmed.
    ConfirmHost,
}

impl Refusal {
    pub fn message(self) -> &'static str {
        match self {
            Self::Key => "A key is printable text of at most 1,000 characters.",
            Self::KeyNeeded => "Enter the API key.",
            Self::AddressNeeded => "Enter the address of the OpenAI-compatible server.",
            Self::NoAddress => "This provider has its own address.",
            Self::Address => "The address must start with http:// or https:// and name a host.",
            Self::Parts => "The address takes no user name, password, query or fragment.",
            Self::PlainHttp => "Plain HTTP is only for a host on your network. Use HTTPS.",
            Self::ConfirmHost => "Confirm this host on your network before saving.",
        }
    }
}

/// A new key, trimmed: printable ASCII, as every provider's keys are.
pub fn key(value: &str) -> Result<String, Refusal> {
    let value = value.trim();
    let fits = (1..=MOST_KEY).contains(&value.len());
    (fits && value.bytes().all(|byte| byte.is_ascii_graphic()))
        .then(|| value.to_string())
        .ok_or(Refusal::Key)
}

/// The address `kind` uses: its own for a native provider, which takes none, or the one sent.
pub fn address_for(
    kind: Kind,
    sent: Option<&str>,
    confirmed: Option<&str>,
) -> Result<Option<Address>, Refusal> {
    match (
        kind.native(),
        sent.map(str::trim).filter(|sent| !sent.is_empty()),
    ) {
        (true, None) => Ok(None),
        (true, Some(_)) => Err(Refusal::NoAddress),
        (false, None) => Err(Refusal::AddressNeeded),
        (false, Some(sent)) => address(sent, confirmed).map(Some),
    }
}

/// An OpenAI-compatible server's address. One on the person's network needs its host confirmed,
/// and only such a host may use plain HTTP.
pub fn address(sent: &str, confirmed: Option<&str>) -> Result<Address, Refusal> {
    let url = Url::parse(sent).map_err(|_not_an_address| Refusal::Address)?;
    let host = host_of(&url)?;
    let local = on_network(&url);
    let confirmed = confirmed.map(|host| host.trim().to_ascii_lowercase());
    if local && confirmed.as_deref() != Some(host.as_str()) {
        return Err(Refusal::ConfirmHost);
    }
    if !local && url.scheme() == "http" {
        return Err(Refusal::PlainHttp);
    }
    Ok(Address {
        url: url.as_str().trim_end_matches('/').to_string(),
        host,
        confirmed: confirmed.filter(|_| local),
    })
}

/// The address's host, with its port when it names one, in lower case; refused with anything but
/// a scheme, a host, a port and a path.
fn host_of(url: &Url) -> Result<String, Refusal> {
    if !matches!(url.scheme(), "http" | "https") {
        return Err(Refusal::Address);
    }
    let extras = [
        !url.username().is_empty(),
        url.password().is_some(),
        url.query().is_some(),
        url.fragment().is_some(),
    ];
    if extras.contains(&true) {
        return Err(Refusal::Parts);
    }
    let host = url.host_str().ok_or(Refusal::Address)?.to_ascii_lowercase();
    Ok(match url.port() {
        Some(port) => format!("{host}:{port}"),
        None => host,
    })
}

/// Names that only a local network resolves.
const LOCAL_SUFFIXES: [&str; 4] = [".local", ".lan", ".internal", ".home.arpa"];

/// Whether the address names a host on the person's network: a private, loopback or link-local
/// address, a name with no dot such as `ollama` beside the Compose stack, or a local-only name.
fn on_network(url: &Url) -> bool {
    match url.host() {
        Some(Host::Ipv4(ip)) => private_ip(IpAddr::V4(ip)),
        Some(Host::Ipv6(ip)) => private_ip(IpAddr::V6(ip)),
        Some(Host::Domain(name)) => local_name(name),
        None => false,
    }
}

fn local_name(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    // `studio.local.` is `studio.local` written as a fully qualified name.
    let name = name.strip_suffix('.').unwrap_or(&name);
    !name.contains('.') || LOCAL_SUFFIXES.iter().any(|suffix| name.ends_with(suffix))
}

/// A private, loopback, link-local or shared (CGNAT, as Tailscale uses) address.
pub fn private_ip(ip: IpAddr) -> bool {
    // An IPv4 address written as IPv6 (`::ffff:127.0.0.1`) is judged as the IPv4 address.
    match ip.to_canonical() {
        IpAddr::V4(ip) => {
            let shared = ip.octets()[0] == 100 && (64..128).contains(&ip.octets()[1]);
            ip.is_private() || ip.is_loopback() || ip.is_link_local() || shared
        }
        IpAddr::V6(ip) => {
            let first = ip.segments()[0];
            ip.is_loopback() || (first & 0xfe00) == 0xfc00 || (first & 0xffc0) == 0xfe80
        }
    }
}

#[cfg(test)]
mod tests;
