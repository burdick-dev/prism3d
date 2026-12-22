//! Home Assistant App admission (ADR 0004). Supervisor owns the ingress
//! session. Its user cache can outlive a change of role, so compare the
//! forwarded identity with an active Core user before granting access.

mod core;
#[cfg(test)]
mod tests;

use std::net::{IpAddr, Ipv4Addr};

use http::{HeaderMap, StatusCode};
use uuid::Uuid;

use self::core::Core;
use crate::sign_in::permissions::{Access, Action};
use crate::{ForwardedIdentity, one};

/// The Supervisor container's documented ingress peer. Never use forwarding
/// headers, a subnet, a hostname or a caller-configurable proxy list here.
pub const SUPERVISOR: Ipv4Addr = Ipv4Addr::new(172, 30, 32, 2);

const ID: &str = "x-remote-user-id";
const GROUPS: &str = "x-remote-user-groups";
const ADMIN: &str = "system-admin";
const MEMBER: &str = "system-users";
const DENIED: StatusCode = StatusCode::FORBIDDEN;
const MISSING: StatusCode = StatusCode::UNAUTHORIZED;
const UNAVAILABLE: StatusCode = StatusCode::SERVICE_UNAVAILABLE;

/// A validated base path for links, never evidence of a person's authority.
/// Core sets this on each ingress request; it must not enter durable labels.
pub fn prefix(peer: IpAddr, headers: &HeaderMap) -> Result<&str, StatusCode> {
    if peer.to_canonical() != SUPERVISOR {
        return Err(DENIED);
    }
    let path = one(headers, "x-ingress-path").ok_or(DENIED)?;
    let token = path.strip_prefix("/api/hassio_ingress/").ok_or(DENIED)?;
    if !(1..=256).contains(&token.len())
        || !token
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
    {
        return Err(DENIED);
    }
    Ok(path)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Role {
    Member,
    Admin,
}

impl Role {
    fn parse(group: &str) -> Result<Self, StatusCode> {
        match group {
            ADMIN => Ok(Self::Admin),
            MEMBER => Ok(Self::Member),
            _ => Err(DENIED),
        }
    }
}

#[derive(Clone)]
pub struct Ingress(Core);

impl Ingress {
    /// Open a separate connection to the fixed Supervisor Core proxy.
    /// The sensor host uses the App credential, never a human session.
    pub async fn core_socket(
        &self,
    ) -> Result<
        tokio_tungstenite::WebSocketStream<
            tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
        >,
        StatusCode,
    > {
        self.0.socket().await
    }

    /// For consumer tests only. Keep both real protocol checks and the
    /// production peer policy; never send the App credential to a fixture.
    #[cfg(feature = "ingress-fixture")]
    pub fn fixture(port: u16) -> Self {
        let mut core = Core::new("fixture".into()).expect("fixture client");
        core.fixture((Ipv4Addr::LOCALHOST, port).into());
        Self(core)
    }

    /// The App credential is only for Supervisor's server-side API.
    pub fn new(token: String) -> Result<Self, &'static str> {
        Core::new(token).map(Self)
    }

    /// Require exactly one canonical Core ID and a single supported group.
    /// Neither the user's name nor local sign-in cookies participate.
    pub async fn verify(
        &self,
        peer: IpAddr,
        headers: &HeaderMap,
    ) -> Result<VerifiedUser, StatusCode> {
        prefix(peer, headers)?;
        let id = one(headers, ID).ok_or(MISSING)?;
        let profile = Uuid::parse_str(id).map_err(|_not_an_id| DENIED)?;
        if profile.is_nil() || profile.simple().to_string() != id {
            return Err(DENIED);
        }
        let role = Role::parse(one(headers, GROUPS).ok_or(MISSING)?)?;
        self.0.confirm(id, role).await?;
        Ok(VerifiedUser {
            profile,
            role,
            core: self.0.clone(),
        })
    }
}

/// Request-local proof. Only `Ingress::verify` constructs one; never
/// serialize it, persist a role, or issue a second login cookie.
#[derive(Clone)]
pub struct VerifiedUser {
    profile: Uuid,
    role: Role,
    core: Core,
}

impl VerifiedUser {
    pub fn profile(&self) -> Uuid {
        self.profile
    }

    pub fn access(&self) -> Access {
        match self.role {
            Role::Member => Access::Member {
                profile: self.profile,
                version: 0,
                printer_ids: Some(Vec::new()),
            },
            Role::Admin => Access::Admin {
                profile: self.profile,
                version: 0,
            },
        }
    }

    pub fn identity(&self) -> ForwardedIdentity {
        match self.role {
            Role::Member => ForwardedIdentity::Member(self.profile),
            Role::Admin => ForwardedIdentity::Admin(self.profile),
        }
    }

    /// Recheck after waits, e.g. provider refresh or a settings change.
    pub async fn authorize(&self, action: Action) -> Result<(), StatusCode> {
        if !self.access().allows(action) {
            return Err(DENIED);
        }
        self.core
            .confirm(&self.profile.simple().to_string(), self.role)
            .await
    }
}
