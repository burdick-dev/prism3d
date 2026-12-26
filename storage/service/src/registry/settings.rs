//! Private Settings protocol shared by release hosts. Host admission happens
//! before JSON extraction; Storage checks the bound caller again at use.

mod edit;
mod overview;
mod policy;

use std::time::Duration;

use prism3d_contracts::host::identity_v1::{Caller, Identity};
use prism3d_contracts::storage::objects_v1::StorageError;
use prism3d_contracts::storage::warnings_v1::Threshold;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{AdminError, Locations, RegistryError};

pub use edit::Update;
pub use overview::Overview;

/// The proposed initial destination for a new policy, not a move or assignment.
#[derive(Serialize)]
pub(super) struct Suggestion {
    pub id: Uuid,
    pub revision: Uuid,
}

// A slow mount or bucket must not keep a request or an owner edit open.
const DEADLINE: Duration = Duration::from_secs(8);

/// Only stable, sanitized failures cross the browser boundary.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum Error {
    #[error("Storage administration is forbidden")]
    Forbidden,
    #[error("Invalid Storage settings")]
    Invalid,
    #[error("Storage changed or the destination is still in use")]
    Conflict,
    #[error("Storage could not confirm the operation")]
    Unavailable,
}

impl Error {
    /// HTTP status for the private Settings handler.
    #[must_use]
    pub fn status(&self) -> u16 {
        match self {
            Self::Forbidden => 403,
            Self::Invalid => 422,
            Self::Conflict => 409,
            Self::Unavailable => 503,
        }
    }

    /// Machine-readable reason independent of the message.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::Forbidden => "forbidden",
            Self::Invalid => "invalid_storage_settings",
            Self::Conflict => "storage_conflict",
            Self::Unavailable => "storage_unavailable",
        }
    }
}

impl From<RegistryError> for Error {
    fn from(value: RegistryError) -> Self {
        AdminError::from(value).into()
    }
}

impl From<AdminError> for Error {
    fn from(value: AdminError) -> Self {
        use AdminError as A;
        use StorageError as S;
        match value {
            A::Forbidden | A::Storage(S::Forbidden) => Self::Forbidden,
            A::InvalidName | A::InvalidLimit | A::Storage(S::InvalidRange) => Self::Invalid,
            A::Missing | A::Conflict | A::Storage(S::Conflict | S::Missing) => Self::Conflict,
            A::Unavailable
            | A::Uncertain
            | A::WrongRoot
            | A::Storage(
                S::Unavailable | S::Uncertain | S::WrongRoot | S::Unverified | S::Capacity,
            ) => Self::Unavailable,
        }
    }
}

/// The wire format uses decimal strings for exact byte counts beyond JS safe integers.
#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Warning {
    Off {},
    Bytes { value: String },
    Percent { value: u8 },
}

impl From<Threshold> for Warning {
    fn from(threshold: Threshold) -> Self {
        match threshold {
            Threshold::Off => Self::Off {},
            Threshold::RemainingBytes(bytes) => Self::Bytes {
                value: bytes.to_string(),
            },
            Threshold::RemainingPercent(value) => Self::Percent { value },
        }
    }
}

fn count(raw: &str) -> Result<u64, Error> {
    if !raw.bytes().all(|b| b.is_ascii_digit()) {
        return Err(Error::Invalid);
    }
    match raw.parse::<u64>() {
        Ok(number) if i64::try_from(number).is_ok() => Ok(number),
        _ => Err(Error::Invalid),
    }
}

/// Probe destinations and load the policy catalog without any owner data.
///
/// # Errors
/// Fails closed on denied admission, inconsistent metadata or a stalled registry.
pub async fn read(
    locations: &Locations,
    identity: &dyn Identity,
    caller: &Caller,
) -> Result<Overview, Error> {
    let admin = locations.admin(identity);
    tokio::time::timeout(DEADLINE, overview::load(&admin, caller))
        .await
        .unwrap_or(Err(Error::Unavailable))
}

/// Apply one administrative command. A host with additional owner bindings
/// must intercept removals and fence them in the owner before `remove_empty`.
///
/// # Errors
/// Rejects unauthorized, invalid and stale requests. After an uncertain
/// outcome reload the catalog rather than replaying the command.
pub async fn apply(
    locations: &Locations,
    identity: &dyn Identity,
    caller: &Caller,
    update: Update,
) -> Result<(), Error> {
    let admin = locations.admin(identity);
    tokio::time::timeout(DEADLINE, update.apply(&admin, caller))
        .await
        .unwrap_or(Err(Error::Unavailable))
}
