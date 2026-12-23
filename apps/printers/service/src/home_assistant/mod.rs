//! Printer power bindings and their scoped read of Host source configuration.

mod power;

use std::{future::Future, pin::Pin, sync::Arc};

use prism3d_contracts::host::configuration_v1::{
    SourceConfiguration as Reader, SourceError, SourceGrant, SourceVersion,
};
use prism3d_home_assistant_protocol::client::{Connect, Error, Socket};
use sqlx::PgConnection;
use uuid::Uuid;

use crate::permissions::Decision;

/// A release-provided provider connection; never exposes an access token.
pub trait PowerProvider: Send + Sync {
    fn load(&self) -> Decision<'_, Option<PowerSource>>;
}

pub trait PowerConnection: Send + Sync {
    fn socket(&self) -> Pin<Box<dyn Future<Output = Result<Socket, Error>> + Send + '_>>;

    /// Legacy shared-schema fence. Hold the exact source and binding through
    /// acknowledgement, using the same transaction as the outlet and grant.
    fn lock_binding<'a>(
        &'a self,
        tx: &'a mut PgConnection,
        printer: Uuid,
        revision: Uuid,
    ) -> Decision<'a, bool>;
}

pub struct PowerSource {
    pub url: String,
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

    async fn current(&self) -> Result<Option<SourceVersion>, SourceError> {
        let (reader, grant) = &*self.registration;
        reader.current_source(grant).await
    }
}

pub(crate) use power::routes;
