//! Committed Machines print records and exact managed-input associations.
//! The Projects reader can neither dispatch nor resolve a transfer or file.

use std::future::Future;
use std::pin::Pin;

use super::replay_v1::check_page;
use crate::binding::Binding;

mod record;

pub use super::replay_v1::{
    Cursor, FeedId, History, HistoryGeneration, PAGE_LIMIT, ReadError, ReplayWindow, VERSION,
};
pub use record::{PrintRevision, RecordedPrint, RecordingThreshold, VerifiedAssociation};

/// Projects' grant for this background read, distinct from status and retention.
///
/// ```compile_fail
/// use prism3d_contracts::machines::print_records_v1::ProjectsPrintGrant;
/// use prism3d_contracts::projects::protected_input_v1::ProjectsAccess;
/// fn not_a_retention_grant(projects: &ProjectsAccess, grant: &ProjectsPrintGrant) {
///     let _ = projects.association(grant);
/// }
/// ```
pub struct ProjectsPrintGrant(Binding);

/// Machines' verifier for the registered Projects consumer.
pub struct MachinesPrintAccess(Binding);

/// Wire the recorded-print feed only when both owners are installed.
#[must_use]
pub fn bind_projects_prints() -> (ProjectsPrintGrant, MachinesPrintAccess) {
    let binding = Binding::new();
    (
        ProjectsPrintGrant(binding.clone()),
        MachinesPrintAccess(binding),
    )
}

impl MachinesPrintAccess {
    /// Check the binding before opening a history snapshot or exposing a gap.
    ///
    /// # Errors
    /// Returns `Forbidden` for an unbound caller.
    pub fn authorize(&self, grant: &ProjectsPrintGrant) -> Result<(), ReadError> {
        if self.0.matches(&grant.0) {
            Ok(())
        } else {
            Err(ReadError::Forbidden)
        }
    }
}

/// One decoded, versioned row at its committed replay position.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommittedChange {
    pub position: u64,
    pub record_version: u16,
    pub record: PrintRevision,
}

/// A validated page from the recorded-print feed's own history and window.
#[derive(Debug, PartialEq, Eq)]
pub struct ChangePage {
    changes: Vec<CommittedChange>,
    next: Cursor,
    more: bool,
}

impl ChangePage {
    /// Validate the complete page from a consistent owner snapshot.
    ///
    /// # Errors
    /// Rejects expired, divergent, unsupported or inconsistent history.
    pub fn from_committed(
        window: ReplayWindow,
        after: Option<Cursor>,
        changes: Vec<CommittedChange>,
    ) -> Result<Self, ReadError> {
        let next = check_page(
            window,
            after,
            changes.iter().map(|row| (row.position, row.record_version)),
        )?;
        Ok(Self {
            changes,
            next,
            more: next.position < window.tail,
        })
    }

    /// Rows ordered by commit, not by print time.
    pub fn changes(&self) -> &[CommittedChange] {
        &self.changes
    }

    /// Last delivered position, or the unchanged checkpoint for an empty page.
    /// An empty first read returns position zero with the feed's history.
    pub fn next(&self) -> Cursor {
        self.next
    }

    /// Whether this snapshot has another page.
    pub fn more(&self) -> bool {
        self.more
    }
}

/// Read committed facts, not device notifications or a queue of work to send.
pub trait PrintRecordsReader: Send + Sync {
    /// Read up to `PAGE_LIMIT` records after the checkpoint; `None` means origin.
    ///
    /// # Errors
    /// Denial, unavailability and replay errors do not advance the checkpoint.
    fn read_changes<'a>(
        &'a self,
        grant: &'a ProjectsPrintGrant,
        after: Option<Cursor>,
    ) -> Pin<Box<dyn Future<Output = Result<ChangePage, ReadError>> + Send + 'a>>;
}
