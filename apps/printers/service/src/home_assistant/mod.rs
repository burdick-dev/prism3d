//! Printer power bindings and their scoped read of Host source configuration.

mod power;

use std::{future::Future, pin::Pin, sync::Arc};

use prism3d_contracts::host::configuration_v1::{
    SourceConfiguration as Reader, SourceError, SourceGrant, SourceHold, SourceVersion,
};
use prism3d_home_assistant_protocol::client::{Connect, Error, Socket};

use crate::permissions::Decision;

/// A release-provided provider connection; never exposes an access token.
pub trait PowerProvider: Send + Sync {
    /// Load the exact saved provider version, or report that none is configured.
    ///
    /// # Errors
    /// Returns a storage error when the Host's current connection is not verifiable.
    fn load(&self) -> Decision<'_, Option<PowerSource>>;
}

/// A provider connection scoped to one saved credential.
pub trait PowerConnection: Send + Sync {
    /// Open an authenticated socket using this saved credential.
    ///
    /// # Errors
    /// Reports a provider, transport, or authentication failure.
    fn socket(&self) -> Pin<Box<dyn Future<Output = Result<Socket, Error>> + Send + '_>>;

    /// Confirm the credentials that opened this connection and hold them stable
    /// until the returned guard is dropped. `None` means they are not current.
    /// This never reads Machines bindings or acquires a Machines lock.
    ///
    /// # Errors
    /// Returns a storage error when Host cannot verify or hold the credential.
    fn hold_credentials(&self) -> Decision<'_, Option<Box<dyn Send>>>;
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
    registration: Arc<(Arc<dyn Reader>, SourceGrant)>,
}

impl SourceConfiguration {
    /// Pair a reader with Printer's release-wired grant.
    #[must_use]
    pub fn new(reader: Arc<dyn Reader>, grant: SourceGrant) -> Self {
        Self {
            registration: Arc::new((reader, grant)),
        }
    }

    async fn hold(&self, expected: SourceVersion) -> Result<SourceHold, SourceError> {
        let (reader, grant) = &*self.registration;
        reader.hold_source(grant, expected).await
    }
}

pub use power::power_source_bindings;
pub(crate) use power::routes;
