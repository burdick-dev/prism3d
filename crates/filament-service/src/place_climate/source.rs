use std::sync::Arc;

use prism3d_contracts::host::configuration_v1::{
    SourceConfiguration, SourceGrant, SourceId, bind_source_configuration,
};
use prism3d_host::source_configuration::PostgresSourceConfiguration;
use sqlx::PgPool;

use crate::Failure;

/// Read the Host-owned source through the same contract in each release.
#[derive(Clone)]
pub(crate) struct Sources(Arc<HostSource>);

struct HostSource {
    port: Box<dyn SourceConfiguration>,
    grant: SourceGrant,
}

impl Sources {
    /// The existing Caddy-separated bundle listener can use the same adapter:
    /// source authority is in the shared Host database, not a new HTTP hop.
    pub(crate) fn from_host_database(pool: PgPool) -> Self {
        let (grant, access) = bind_source_configuration();
        Self(Arc::new(HostSource {
            port: Box::new(PostgresSourceConfiguration::new(pool, access)),
            grant,
        }))
    }

    pub(super) async fn current(&self) -> Result<Option<SourceId>, Failure> {
        Ok(self
            .0
            .port
            .current_source(&self.0.grant)
            .await?
            .map(|version| version.source))
    }
}
