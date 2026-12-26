//! Installation-local Observations owner. No printer or provider connections.

pub mod capture;
mod dryer;
mod history;
mod store;

use std::{future::Future, num::NonZeroU32, path::Path, pin::Pin};

use chrono::{DateTime, Utc};
use prism3d_contracts::observations::dryer_inputs_v1::DryerInputBinding;
use prism3d_contracts::observations::measurements_v1::{
    BindingRevision, BindingScope, Cursor, HistoryAccess, HistoryGrant, HistoryReader,
    HistorySlice, Latest, MeasurementWriter, Observation, ProducerAccess, ProducerGrant, ReadError,
    ReadPurpose, ReplayError, ReplayPage, ReplayReader, Resource, Series, SourceGeneration,
    SourceId, TimeRange, WriteError, WriteOutcome,
};
use prism3d_contracts::snapshots_v1::History;
use prism3d_snapshots::{Config, Participant};
use tokio::sync::broadcast;

pub use store::StartError;
use store::Store;

// Bound allocations even if a caller asks for the largest representable page.
const MAX_ROWS: NonZeroU32 = NonZeroU32::new(4096).expect("positive row bound");
// Bound queued hints independently of the size of a measurement or journal.
const NOTICE_CAPACITY: usize = 64;

/// One graph, independent of any narrower interval granted to a reader.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct GraphBinding {
    pub resource: Resource,
    pub revision: BindingRevision,
    pub series: Series,
}

impl From<BindingScope> for GraphBinding {
    fn from(scope: BindingScope) -> Self {
        Self {
            resource: scope.resource,
            revision: scope.revision,
            series: scope.series,
        }
    }
}

/// Monotonic graph expiry never removes evidence needed by other purposes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GraphExpiry {
    /// Keep samples at the boundary and later, including late arrivals.
    Before(DateTime<Utc>),
    /// The binding has ended. A replacement must use a new revision.
    Clear,
}

/// Trusted release handle. Give each consumer only its registered ports.
pub struct Observations {
    store: Store,
    notices: broadcast::Sender<Series>,
    dryer_notices: broadcast::Sender<DryerInputBinding>,
    graph_notices: broadcast::Sender<GraphBinding>,
}

impl Observations {
    /// Open a dedicated local file, given independently verified deployment history.
    ///
    /// # Errors
    /// Refuses a peer database, unavailable store or mismatched history.
    pub async fn sqlite(path: &Path, history: History) -> Result<Self, StartError> {
        Ok(Self::new(Store::sqlite(path, history).await?))
    }

    /// Open the explicitly configured PostgreSQL database instead of SQLite.
    ///
    /// # Errors
    /// Refuses invalid configuration or a database that cannot be verified.
    pub async fn postgres(url: &str, history: History) -> Result<Self, StartError> {
        Ok(Self::new(Store::postgres(url, history).await?))
    }

    fn new(store: Store) -> Self {
        // Only a hint for the trusted router. A lagging subscriber catches
        // up through its scoped cursor rather than buffering payloads.
        let (notices, _) = broadcast::channel(NOTICE_CAPACITY);
        let (dryer_notices, _) = broadcast::channel(NOTICE_CAPACITY);
        let (graph_notices, _) = broadcast::channel(NOTICE_CAPACITY);
        Self {
            store,
            notices,
            dryer_notices,
            graph_notices,
        }
    }

    /// Register a source or atomically replace its current generation.
    /// This is a release operation, never delegated to producers.
    ///
    /// # Errors
    /// Refuses stale, reused or competing registrations and database failures.
    pub async fn activate(
        &self,
        source: SourceId,
        previous: Option<SourceGeneration>,
        next: SourceGeneration,
    ) -> Result<(), WriteError> {
        Ok(self.store.activate(source, previous, next).await?)
    }

    /// Check which generation is active after a lost activation response.
    /// Only the trusted release may inspect registration. This is a point-in-time
    /// answer, not a grant: submission still checks the generation at commit.
    ///
    /// # Errors
    /// Returns `ReadError::Unavailable` if registration cannot be read.
    pub async fn active_generation(
        &self,
        source: SourceId,
    ) -> Result<Option<SourceGeneration>, ReadError> {
        self.store.active_generation(source).await
    }

    /// Bind one submission port to the verifier retained by the release.
    pub fn writer(&self, access: ProducerAccess) -> impl MeasurementWriter + use<> {
        Writer {
            store: self.store.clone(),
            notices: self.notices.clone(),
            access,
        }
    }

    /// Bind one resource owner's history and replay ports to its verifier.
    pub fn reader(&self, access: HistoryAccess) -> impl HistoryReader + ReplayReader + use<> {
        Reader {
            store: self.store.clone(),
            access,
        }
    }

    /// Subscribe the trusted release router before starting durable catch-up.
    #[must_use]
    pub fn subscribe(&self) -> broadcast::Receiver<Series> {
        self.notices.subscribe()
    }

    /// Advance the graph boundary from verified owner policy or retirement.
    /// Only the trusted release can do this, not a reader or producer.
    /// Older boundaries and retries leave the graph unchanged.
    ///
    /// # Errors
    /// Returns `WriteError::Unavailable` if the owner cannot verify or commit.
    pub async fn expire_graph(
        &self,
        binding: GraphBinding,
        expiry: GraphExpiry,
    ) -> Result<(), WriteError> {
        if self.store.expire_graph(binding, expiry).await? {
            let _ = self.graph_notices.send(binding);
        }
        Ok(())
    }

    /// Subscribe the trusted router to committed expiry changes. On lag,
    /// refetch authorized graphs; never forward binding keys as read grants.
    #[must_use]
    pub fn subscribe_expiry(&self) -> broadcast::Receiver<GraphBinding> {
        self.graph_notices.subscribe()
    }

    /// Bind this owner's database image port for the snapshot coordinator.
    #[must_use]
    pub fn snapshot(&self, config: Config) -> Participant {
        self.store.snapshot(config)
    }
}

type Reply<'a, T, E> = Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

struct Writer {
    store: Store,
    notices: broadcast::Sender<Series>,
    access: ProducerAccess,
}

impl MeasurementWriter for Writer {
    fn submit<'a>(
        &'a self,
        grant: &'a ProducerGrant,
        input: Observation,
    ) -> Reply<'a, WriteOutcome, WriteError> {
        Box::pin(async move {
            self.access.authorize(grant, input.series)?;
            let outcome = self.store.submit(input).await?;
            if outcome == WriteOutcome::Committed {
                // No listeners is normal during startup. A lost notice cannot undo a commit.
                let _ = self.notices.send(input.series);
            }
            Ok(outcome)
        })
    }
}

struct Reader {
    store: Store,
    access: HistoryAccess,
}

impl HistoryReader for Reader {
    fn latest<'a>(&'a self, grant: &'a HistoryGrant) -> Reply<'a, Latest, ReadError> {
        Box::pin(async move {
            let scope = self.access.authorize(grant, ReadPurpose::History)?;
            let observation = self.store.latest(scope).await?;
            Ok(Latest {
                as_of: Utc::now(),
                observation,
            })
        })
    }

    fn range<'a>(
        &'a self,
        grant: &'a HistoryGrant,
        range: TimeRange,
        budget: NonZeroU32,
    ) -> Reply<'a, HistorySlice, ReadError> {
        Box::pin(async move {
            let scope = self.access.authorize_range(grant, range)?;
            self.store.range(scope, range, budget.min(MAX_ROWS)).await
        })
    }
}

impl ReplayReader for Reader {
    fn catch_up<'a>(
        &'a self,
        grant: &'a HistoryGrant,
        after: Option<Cursor>,
        limit: NonZeroU32,
    ) -> Reply<'a, ReplayPage, ReplayError> {
        Box::pin(async move {
            let scope = self.access.authorize(grant, ReadPurpose::Recovery)?;
            self.store.replay(scope, after, limit.min(MAX_ROWS)).await
        })
    }
}
