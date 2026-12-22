use std::num::NonZeroU64;

use chrono::{DateTime, Utc};

use super::ReadError;
use crate::machines::JobId;
use crate::machines::dispatch_v1::{AttemptId, DispatchBinding, MachineBinding};
use crate::projects::protected_input_v1::RecordedInput;

/// The evidence that qualified the observed job for Machines' print history.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordingThreshold {
    Acceptance,
    FirstFlow,
    Completion,
}

/// One qualifying physical print, independent of FDM usage and dispatch.
/// Its identity and qualification are immutable across association revisions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecordedPrint {
    pub print: JobId,
    pub target: MachineBinding,
    pub threshold: RecordingThreshold,
    pub recorded_at: DateTime<Utc>,
}

/// Machines' durable, independently verified link to the exact attempt and
/// protected input. Only the registered owner read can establish provenance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedAssociation {
    pub print: JobId,
    pub attempt: AttemptId,
    pub dispatch: DispatchBinding,
}

/// Full revision of one qualifying record. An absent association says only
/// that no managed input was verified in this revision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrintRevision {
    print: RecordedPrint,
    revision: NonZeroU64,
    association: Option<Box<VerifiedAssociation>>,
}

impl PrintRevision {
    /// Build a revision from Machines' committed recording and optional link.
    /// The owner adapter verifies the evidence; shape validation alone cannot
    /// establish that bytes were used or a physical print occurred.
    ///
    /// # Errors
    /// Rejects a link for another print, machine or binding revision, or an invalid
    /// plate/format pair.
    pub fn from_verified(
        print: RecordedPrint,
        revision: NonZeroU64,
        association: Option<VerifiedAssociation>,
    ) -> Result<Self, ReadError> {
        if let Some(link) = &association
            && (link.print != print.print
                || link.dispatch.target != print.target
                || link.dispatch.execution.input.check_selection().is_err())
        {
            return Err(ReadError::InvalidHistory);
        }
        Ok(Self {
            print,
            revision,
            association: association.map(Box::new),
        })
    }

    /// The immutable Machines print fact.
    pub fn print(&self) -> RecordedPrint {
        self.print
    }

    /// Nonzero revision number for this print, not a checkpoint.
    pub fn revision(&self) -> NonZeroU64 {
        self.revision
    }

    /// The verified association as of this revision, if established.
    pub fn association(&self) -> Option<&VerifiedAssociation> {
        self.association.as_deref()
    }

    /// Project verified evidence into Projects retention's existing input shape.
    /// Projects must still validate provenance and the exact existing hold.
    pub fn recorded_input(&self) -> Option<RecordedInput> {
        self.association().map(|link| RecordedInput {
            print: self.print.print,
            revision: self.revision,
            execution: link.dispatch.execution,
        })
    }

    /// Compare to the receiver's saved revision of this print, after fencing
    /// the source and history. `false` means an identical or stale delivery.
    ///
    /// # Errors
    /// Rejects a changed print, different facts at equal revision, or a
    /// retraction or retargeting of a verified link.
    pub fn is_newer_than(&self, saved: &Self) -> Result<bool, ReadError> {
        if self.print != saved.print {
            return Err(ReadError::InvalidHistory);
        }
        let (earlier, later) = if self.revision < saved.revision {
            (self, saved)
        } else {
            (saved, self)
        };
        if (self.revision == saved.revision || earlier.association.is_some())
            && earlier.association != later.association
        {
            return Err(ReadError::InvalidHistory);
        }
        Ok(self.revision > saved.revision)
    }
}
