use std::sync::Arc;

use prism3d_contracts::host::configuration_v1::{
    SourceError, SourceGrant, SourceHold, SourceId, bind_source_configuration,
};
use prism3d_home_assistant::place_sensors::PlaceSourceConfiguration;
use prism3d_host::source_configuration::PostgresSourceConfiguration;
use sqlx::PgPool;
use uuid::Uuid;

use crate::Failure;

/// Read the Host-owned source through the same contract in each release.
#[derive(Clone)]
pub struct Sources(Arc<HostSource>);

struct HostSource {
    port: Arc<dyn PlaceSourceConfiguration>,
    grant: SourceGrant,
    database: Database,
}

#[derive(PartialEq, Eq)]
enum Database {
    Shared,
    Separate,
}

/// Authority for the current dryer meter while operating on Filament's database.
pub(crate) enum MeterSource {
    Shared,
    Disconnected,
    Held { source: SourceId, _hold: SourceHold },
}

#[derive(Clone, Copy)]
pub(crate) enum MeterScope {
    Shared,
    Separate(Option<SourceId>),
}

impl MeterSource {
    pub(crate) fn scope(&self) -> MeterScope {
        match self {
            Self::Shared => MeterScope::Shared,
            Self::Disconnected => MeterScope::Separate(None),
            Self::Held { source, .. } => MeterScope::Separate(Some(*source)),
        }
    }
}

impl MeterScope {
    pub(crate) fn filter(self) -> (bool, Option<Uuid>) {
        match self {
            // The legacy view resolves the source in the same transaction.
            Self::Shared => (true, None),
            Self::Separate(source) => (false, source.map(Uuid::from)),
        }
    }
}

impl Sources {
    /// The existing Caddy-separated bundle listener can use the same adapter:
    /// source authority is in the shared Host database, not a new HTTP hop.
    pub(crate) fn from_host_database(pool: PgPool) -> Self {
        let (grant, access) = bind_source_configuration();
        Self(Arc::new(HostSource {
            port: Arc::new(PostgresSourceConfiguration::new(pool, access)),
            grant,
            database: Database::Shared,
        }))
    }

    /// Wire the configured Host source without giving Filament the Host database.
    pub fn from_release(port: Arc<dyn PlaceSourceConfiguration>, grant: SourceGrant) -> Self {
        Self(Arc::new(HostSource {
            port,
            grant,
            database: Database::Separate,
        }))
    }

    pub(super) fn separate(&self) -> bool {
        self.0.database == Database::Separate
    }

    pub(super) async fn hold_selection(
        &self,
        source: Uuid,
        address: &str,
    ) -> Result<Option<SourceHold>, Failure> {
        if self.separate() {
            Ok(Some(
                self.0
                    .port
                    .hold_selection(&self.0.grant, source.into(), address)
                    .await?,
            ))
        } else {
            Ok(None)
        }
    }

    pub(crate) async fn meter_source(&self) -> Result<MeterSource, SourceError> {
        if !self.separate() {
            return Ok(MeterSource::Shared);
        }
        let Some(version) = self.0.port.current_source(&self.0.grant).await? else {
            return Ok(MeterSource::Disconnected);
        };
        let hold = self.0.port.hold_source(&self.0.grant, version).await?;
        Ok(MeterSource::Held {
            source: version.source,
            _hold: hold,
        })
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
