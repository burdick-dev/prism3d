//! Host v1 view of the installed Home Assistant source. No query loads credentials.

use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

use prism3d_contracts::host::configuration_v1::{
    SourceAccess, SourceConfiguration, SourceError, SourceGrant, SourceHold, SourceId,
    SourceVersion,
};
use prism3d_home_assistant::place_sensors::PlaceSourceConfiguration;
use prism3d_host_db::{Pool, Transaction};
use tokio::time::timeout;

mod store;
#[cfg(test)]
mod tests;

const SOURCE_WAIT: Duration = Duration::from_secs(5);

/// Non-secret Home Assistant source reads for one release-registered consumer.
pub struct HostSourceConfiguration {
    pool: Pool,
    access: SourceAccess,
}

enum Selection<'a> {
    Revision(SourceVersion),
    Place(SourceId, &'a str),
}

impl HostSourceConfiguration {
    /// Bind to the release's migrated database and the verifier for this consumer.
    #[must_use]
    pub fn new(pool: Pool, access: SourceAccess) -> Self {
        Self { pool, access }
    }

    async fn hold(
        &self,
        grant: &SourceGrant,
        selection: Selection<'_>,
    ) -> Result<SourceHold, SourceError> {
        self.access.authorize(grant)?;
        bounded(store::acquire(&self.pool, selection))
            .await?
            .map(SourceHold::from_guard)
            .ok_or(SourceError::Changed)
    }

    /// Verify the exact version on this Host's existing Admin transaction.
    /// Keep that transaction until the consuming owner's work finishes.
    ///
    /// # Errors
    /// Refuses a different registration, changed source, or unverifiable fence.
    pub async fn check_version(
        &self,
        grant: &SourceGrant,
        tx: &mut Transaction<'_>,
        expected: SourceVersion,
    ) -> Result<(), SourceError> {
        self.check(tx, grant, Selection::Revision(expected)).await
    }

    async fn check(
        &self,
        tx: &mut Transaction<'_>,
        grant: &SourceGrant,
        selection: Selection<'_>,
    ) -> Result<(), SourceError> {
        self.access.authorize(grant)?;
        let matched = bounded(async {
            tx.limit_source_wait().await?;
            store::matches(tx, selection).await
        })
        .await?;
        matched.then_some(()).ok_or(SourceError::Changed)
    }
}

impl SourceConfiguration for HostSourceConfiguration {
    fn current_source<'a>(
        &'a self,
        grant: &'a SourceGrant,
    ) -> Pin<Box<dyn Future<Output = Result<Option<SourceVersion>, SourceError>> + Send + 'a>> {
        Box::pin(async {
            self.access.authorize(grant)?;
            bounded(store::read(&self.pool)).await
        })
    }

    fn hold_source<'a>(
        &'a self,
        grant: &'a SourceGrant,
        expected: SourceVersion,
    ) -> Pin<Box<dyn Future<Output = Result<SourceHold, SourceError>> + Send + 'a>> {
        Box::pin(self.hold(grant, Selection::Revision(expected)))
    }
}

impl PlaceSourceConfiguration for HostSourceConfiguration {
    fn hold_selection<'a>(
        &'a self,
        grant: &'a SourceGrant,
        source: SourceId,
        address: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<SourceHold, SourceError>> + Send + 'a>> {
        Box::pin(self.hold(grant, Selection::Place(source, address)))
    }

    fn check_selection_in<'a>(
        &'a self,
        grant: &'a SourceGrant,
        tx: &'a mut Transaction<'_>,
        source: SourceId,
        address: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<(), SourceError>> + Send + 'a>> {
        Box::pin(self.check(tx, grant, Selection::Place(source, address)))
    }

    fn current_source_in<'a>(
        &'a self,
        grant: &'a SourceGrant,
        tx: &'a mut Transaction<'_>,
    ) -> Pin<Box<dyn Future<Output = Result<Option<SourceVersion>, SourceError>> + Send + 'a>> {
        Box::pin(async {
            self.access.authorize(grant)?;
            bounded(async {
                tx.limit_source_wait().await?;
                store::read_held(tx).await
            })
            .await
        })
    }
}

async fn bounded<T>(operation: impl Future<Output = sqlx::Result<T>>) -> Result<T, SourceError> {
    match timeout(SOURCE_WAIT, operation).await {
        Ok(Ok(outcome)) => Ok(outcome),
        Ok(Err(error)) => {
            tracing::error!(%error, "Home Assistant source configuration could not be proved");
            Err(SourceError::Unavailable)
        }
        Err(elapsed) => {
            tracing::error!(%elapsed, "Home Assistant source configuration timed out");
            Err(SourceError::Unavailable)
        }
    }
}
