//! In-process compatibility for the existing Filament place sensor projection.
//! This does not expose a provider connection, generic readings or history.

#[cfg(test)]
pub(crate) mod tests;

use std::{future::Future, pin::Pin, sync::Arc};

use prism3d_contracts::host::{
    configuration_v1::{
        SourceConfiguration, SourceError, SourceGrant, SourceHold, SourceId, SourceVersion,
    },
    source_bindings_v1::{SourceBindings, SourceBindingsGrant},
};
#[cfg(test)]
use prism3d_host_db::Pool;
use prism3d_host_db::Transaction;

use crate::observations::storage;

pub use storage::{
    Binding as PlaceBinding, Bindings as PlaceBindings, Observation as PlaceReading,
};

/// Host source validation for the existing picker, which sends an ID and address.
pub trait PlaceSourceConfiguration: SourceConfiguration {
    /// Hold this exact picker selection through Filament's local binding commit.
    ///
    /// # Errors
    /// Refuses a different registration, stale selection, or unverifiable source.
    fn hold_selection<'a>(
        &'a self,
        grant: &'a SourceGrant,
        source: SourceId,
        address: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<SourceHold, SourceError>> + Send + 'a>>;

    /// Verify the picker selection on this Host's existing Admin transaction.
    /// Keep that transaction through the Filament commit; on SQLite its writer
    /// reservation already fences source changes.
    ///
    /// # Errors
    /// Refuses a different registration, stale selection, or unverifiable source.
    fn check_selection_in<'a>(
        &'a self,
        grant: &'a SourceGrant,
        tx: &'a mut Transaction<'_>,
        source: SourceId,
        address: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<(), SourceError>> + Send + 'a>>;

    /// Read and fence the current meter source on this Host's existing Admin
    /// transaction. Keep that transaction through the Filament commit.
    ///
    /// # Errors
    /// Refuses an unregistered grant or an unverifiable source.
    fn current_source_in<'a>(
        &'a self,
        grant: &'a SourceGrant,
        tx: &'a mut Transaction<'_>,
    ) -> Pin<Box<dyn Future<Output = Result<Option<SourceVersion>, SourceError>> + Send + 'a>>;
}

type Query<'a, T> = Pin<Box<dyn Future<Output = sqlx::Result<T>> + Send + 'a>>;

/// The release's Filament place sensor adapter, operating only on Filament's database.
pub trait PlaceSensors: SourceBindings {
    /// Read the assignments for the exact Host source used for the provider snapshot.
    ///
    /// # Errors
    /// Fails if Filament's assignments cannot be read.
    fn bindings<'a>(&'a self, source: SourceId, address: &'a str) -> Query<'a, PlaceBindings>;

    /// Publish only measurements that still match, and return the current assignments.
    /// Host holds its source fence. The owner fences binding changes until local commit.
    ///
    /// # Errors
    /// Fails if the owner cannot verify the bindings or commit the projection.
    fn publish<'a>(
        &'a self,
        source: SourceId,
        address: &'a str,
        readings: Vec<PlaceReading>,
    ) -> Query<'a, PlaceBindings>;

    /// Mark current observations unavailable, then return current assignments for retry.
    /// Host holds its source fence.
    ///
    /// # Errors
    /// Fails if the owner cannot verify the bindings or mark readings unavailable.
    fn reset<'a>(&'a self, source: SourceId, address: &'a str) -> Query<'a, PlaceBindings>;

    /// Revoke the old projection under Host's exclusive source fence before it changes.
    ///
    /// # Errors
    /// Fails if the owner cannot remove the source's projected readings.
    fn forget(&self, source: SourceId) -> Query<'_, ()>;
}

#[derive(Clone)]
pub(crate) enum Places {
    Absent,
    /// In-crate provider fixtures exercise the legacy projection SQL only.
    #[cfg(test)]
    Shared,
    Separate {
        sensors: Arc<dyn PlaceSensors>,
        grant: Arc<SourceBindingsGrant>,
    },
}

impl Places {
    pub(crate) async fn bindings(
        &self,
        #[cfg(test)] pool: &Pool,
        source: SourceId,
        address: &str,
    ) -> sqlx::Result<PlaceBindings> {
        match self {
            Self::Absent => Ok(PlaceBindings::new()),
            #[cfg(test)]
            Self::Shared => {
                let pool = pool
                    .postgres()
                    .expect("the shared-schema fixture uses PostgreSQL");
                storage::shared_bindings(&mut *pool.acquire().await?, source, address).await
            }
            Self::Separate { sensors, .. } => sensors.bindings(source, address).await,
        }
    }
}
