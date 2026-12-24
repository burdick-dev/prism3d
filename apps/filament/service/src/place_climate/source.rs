use std::sync::Arc;

use prism3d_contracts::host::configuration_v1::{SourceError, SourceGrant, SourceHold, SourceId};
use prism3d_home_assistant::place_sensors::PlaceSourceConfiguration;
use prism3d_host::HostTransaction;
use uuid::Uuid;

use crate::Failure;

/// Read the Host-owned source through the same contract in each release.
#[derive(Clone)]
pub struct Sources(Option<Arc<HostSource>>);

struct HostSource {
    port: Arc<dyn PlaceSourceConfiguration>,
    grant: SourceGrant,
}

/// Authority for the current dryer meter while operating on Filament's database.
pub(crate) enum MeterSource {
    Disconnected,
    Held {
        source: SourceId,
        // The local admin operation keeps its existing Host guard instead.
        _hold: Option<SourceHold>,
    },
}

pub(crate) type MeterScope = Option<SourceId>;

impl MeterSource {
    pub(crate) fn scope(&self) -> MeterScope {
        match self {
            Self::Disconnected => None,
            Self::Held { source, .. } => Some(*source),
        }
    }
}

impl Sources {
    /// Wire the configured Host source without giving Filament the Host database.
    pub fn from_release(port: Arc<dyn PlaceSourceConfiguration>, grant: SourceGrant) -> Self {
        Self(Some(Arc::new(HostSource { port, grant })))
    }

    /// Route fixtures have no Host source to read or change.
    pub(crate) fn disconnected() -> Self {
        Self(None)
    }

    pub(super) async fn hold_selection(
        &self,
        authority: Option<&mut HostTransaction<'static>>,
        source: Uuid,
        address: &str,
    ) -> Result<Option<SourceHold>, Failure> {
        let host = self.0.as_ref().ok_or(SourceError::Changed)?;
        if let Some(tx) = authority {
            host.port
                .check_selection_in(&host.grant, tx, source.into(), address)
                .await?;
            return Ok(None);
        }
        let hold = host
            .port
            .hold_selection(&host.grant, source.into(), address)
            .await?;
        Ok(Some(hold))
    }

    pub(crate) async fn meter_source(&self) -> Result<MeterSource, SourceError> {
        self.meter_source_with(None).await
    }

    pub(crate) async fn meter_source_with(
        &self,
        authority: Option<&mut HostTransaction<'static>>,
    ) -> Result<MeterSource, SourceError> {
        let Some(host) = &self.0 else {
            return Ok(MeterSource::Disconnected);
        };
        if let Some(tx) = authority {
            let version = host.port.current_source_in(&host.grant, tx).await?;
            return Ok(
                version.map_or(MeterSource::Disconnected, |version| MeterSource::Held {
                    source: version.source,
                    _hold: None,
                }),
            );
        }
        let Some(version) = host.port.current_source(&host.grant).await? else {
            return Ok(MeterSource::Disconnected);
        };
        let hold = host.port.hold_source(&host.grant, version).await?;
        Ok(MeterSource::Held {
            source: version.source,
            _hold: Some(hold),
        })
    }
}
