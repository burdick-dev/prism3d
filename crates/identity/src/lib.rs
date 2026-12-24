//! Local profile enrollment, sign-in cookies and the identity a host forwards after admission.
//! Only the sign-in host uses the profile store. A bundled service consumes the
//! forwarded identity, not the host's cookies, credentials or database tables.

mod app;
pub mod bootstrap;
pub mod cookie;
pub mod cookie_headers;
mod database;
pub mod device_codes;
pub mod ingress;
mod pages;
pub mod profiles;
pub mod sign_in;

pub use app::{AppState as Host, Product};
pub use prism3d_http as error;
pub use sign_in::{Provider, Secrets, public_origin, read_providers, read_providers_file};

use http::{HeaderMap, HeaderValue};
use uuid::Uuid;

#[derive(Debug, thiserror::Error)]
pub enum PermissionError {
    #[error("this profile is not authorized")]
    Denied,
    #[error("the profile or workshop changed; review it again")]
    Conflict,
    #[error("keep at least one Admin who can sign in")]
    LastAdmin,
    #[error("workshop permissions unavailable")]
    Database(#[from] sqlx::Error),
}

const ROLE: &str = "x-prism3d-role";
const PROFILE: &str = "x-prism3d-profile";

/// These headers are not credentials. Only read them behind a proxy that removes
/// client-supplied values and forwards the session check's decision.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ForwardedIdentity {
    Guest,
    Member(Uuid),
    Admin(Uuid),
}

impl ForwardedIdentity {
    /// Create a fresh set of identity headers, never copying the browser's headers.
    pub fn headers(self) -> HeaderMap {
        let (role, profile) = match self {
            Self::Guest => ("guest", None),
            Self::Member(id) => ("member", Some(id)),
            Self::Admin(id) => ("admin", Some(id)),
        };
        let mut headers = HeaderMap::new();
        headers.insert(ROLE, HeaderValue::from_static(role));
        if let Some(id) = profile {
            headers.insert(
                PROFILE,
                id.to_string().parse().expect("UUID is a header value"),
            );
        }
        headers
    }

    /// Guest is an explicit admission decision. Missing or ambiguous headers
    /// are not a decision, even when the request would only read inventory.
    pub fn from_headers(headers: &HeaderMap) -> Option<Self> {
        let profile = || Uuid::parse_str(one(headers, PROFILE)?).ok();
        match one(headers, ROLE)? {
            "guest" if !headers.contains_key(PROFILE) => Some(Self::Guest),
            "member" => Some(Self::Member(profile()?)),
            "admin" => Some(Self::Admin(profile()?)),
            _ => None,
        }
    }
}

/// An editor may still be open after the session switched accounts. This
/// precondition can only refuse a request, never select the acting profile.
pub fn matches_profile(headers: &HeaderMap, verified: Uuid) -> bool {
    const EXPECTED: &str = "x-filament-if-profile";
    !headers.contains_key(EXPECTED)
        || one(headers, EXPECTED).is_some_and(|id| id == verified.to_string())
}

fn one<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    let mut values = headers.get_all(name).iter();
    let value = values.next()?.to_str().ok()?;
    values.next().is_none().then_some(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn admission_round_trips_only_the_role_and_applicable_profile() {
        let id = Uuid::from_u128(42);
        for caller in [
            ForwardedIdentity::Guest,
            ForwardedIdentity::Member(id),
            ForwardedIdentity::Admin(id),
        ] {
            let headers = caller.headers();
            assert_eq!(ForwardedIdentity::from_headers(&headers), Some(caller));
            assert_eq!(
                headers.len(),
                if caller == ForwardedIdentity::Guest {
                    1
                } else {
                    2
                }
            );
        }
    }
}
