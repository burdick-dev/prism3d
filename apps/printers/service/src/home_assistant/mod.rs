//! Printer power bindings and their scoped read of Host source configuration.

mod power;

use std::{future::Future, pin::Pin, sync::Arc};

use axum::http::HeaderMap;
use prism3d_contracts::host::configuration_v1::{
    SourceConfiguration as Reader, SourceError, SourceGrant, SourceHold, SourceVersion,
};
use prism3d_home_assistant_protocol::client::{Connect, Error, Socket};

use crate::permissions::{Decision, GrantHold};

/// A release-provided provider connection; never exposes an access token.
pub trait PowerProvider: Send + Sync {
    /// Load the exact saved provider version, or report that none is configured.
    ///
    /// # Errors
    /// Returns a storage error when the Host's current connection is not verifiable.
    fn load(&self) -> Decision<'_, Option<PowerSource>>;
}

/// The source evidence required by an authorized power operation.
pub enum PowerCheck {
    /// A binding is based on discovery against this exact saved revision.
    SourceVersion,
    /// Dispatch must use a socket authenticated with the still-current credential.
    Credentials,
}

/// Why Host could not fence an administrator's power operation.
#[derive(Debug, thiserror::Error)]
pub enum PowerHoldError {
    #[error("the caller cannot administer power")]
    Forbidden,
    #[error("power authorization is unavailable")]
    Authority(#[source] sqlx::Error),
    #[error(transparent)]
    Source(#[from] SourceError),
    #[error("the confirmed power credential is no longer current")]
    CredentialsChanged,
    #[error("the confirmed power credential could not be checked")]
    Credentials(#[source] sqlx::Error),
}

/// An owned, opaque hold on both the caller's authority and the checked source.
pub type PowerDecision<'a> =
    Pin<Box<dyn Future<Output = Result<GrantHold, PowerHoldError>> + Send + 'a>>;

/// A provider connection scoped to one saved credential.
pub trait PowerConnection: Send + Sync {
    /// Open an authenticated socket using this saved credential.
    ///
    /// # Errors
    /// Reports a provider, transport, or authentication failure.
    fn socket(&self) -> Pin<Box<dyn Future<Output = Result<Socket, Error>> + Send + '_>>;

    /// Recheck Admin and the requested source evidence under one Host fence,
    /// then hold both until the guard drops. This never takes a Machines lock.
    ///
    /// # Errors
    /// Returns a refusal when authority or the source cannot be verified and held.
    fn hold<'a>(&'a self, headers: &'a HeaderMap, check: PowerCheck) -> PowerDecision<'a>;
}

/// A loaded connection and its non-secret selection metadata.
pub struct PowerSource {
    pub url: String,
    pub version: SourceVersion,
    pub connection: Box<dyn PowerConnection>,
}

impl Connect for PowerSource {
    async fn socket(&self) -> Result<Socket, Error> {
        self.connection.socket().await
    }
}

/// The non-secret source reader and registration supplied by the release.
#[derive(Clone)]
pub struct SourceConfiguration {
    reader: Arc<dyn Reader>,
    grant: Arc<SourceGrant>,
}

impl SourceConfiguration {
    /// Pair a reader with Printer's release-wired grant.
    #[must_use]
    pub fn new(reader: Arc<dyn Reader>, grant: impl Into<Arc<SourceGrant>>) -> Self {
        Self {
            reader,
            grant: grant.into(),
        }
    }

    async fn hold(&self, expected: SourceVersion) -> Result<SourceHold, SourceError> {
        self.reader.hold_source(&self.grant, expected).await
    }
}

pub use power::power_source_bindings;
pub(crate) use power::routes;
