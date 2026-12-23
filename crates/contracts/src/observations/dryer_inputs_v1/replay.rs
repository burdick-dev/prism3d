use std::{collections::HashSet, future::Future, num::NonZeroU32, pin::Pin};

use super::super::measurements_v1::{HistoryId, Timeline};

use super::{
    AuthorizedDryerInputScope, DryerInput, DryerInputGrant, DryerInputScope, DryerReaderId, VERSION,
};

/// Durable checkpoint for one exact reader, binding, interval and history.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DryerInputCursor {
    pub version: u16,
    pub reader: DryerReaderId,
    pub scope: DryerInputScope,
    pub history: HistoryId,
    pub timeline: Timeline,
    pub position: u64,
}

/// The replay bounds from the same consistent owner snapshot as the inputs.
/// Positions count only pairs visible to this exact reader and scope.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DryerInputWindow {
    pub reader: DryerReaderId,
    pub scope: DryerInputScope,
    pub history: HistoryId,
    pub timeline: Timeline,
    /// Greatest pruned position, or zero before pruning.
    pub floor: u64,
    pub tail: u64,
}

/// One captured projection at its immutable, scope-visible commit position.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CommittedDryerInput {
    pub position: u64,
    pub version: u16,
    pub input: DryerInput,
}

/// Replay failures never return a partial page or advance the checkpoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum DryerReplayError {
    #[error("the dryer reader is not authorized")]
    Forbidden,
    #[error("Observations cannot establish the replay state")]
    Unavailable,
    #[error("the replay evidence does not belong to the authorized reader and scope")]
    WrongScope,
    #[error("the checkpoint belongs to a different history or restore timeline")]
    DifferentHistory,
    #[error("the checkpoint is older than retained inputs")]
    Expired,
    #[error("required input coverage is broken or the replay page is inconsistent")]
    Gap,
    #[error("the checkpoint is ahead of the committed tail")]
    Ahead,
    #[error("unsupported dryer input checkpoint version {0}")]
    CursorVersion(u16),
    #[error("unsupported dryer input record version {0}")]
    InputVersion(u16),
}

impl DryerInputWindow {
    /// Check a checkpoint against the authorized scope and retained bounds.
    /// `None` begins at zero and never bypasses expiry by jumping to the floor.
    ///
    /// # Errors
    /// Refuses wrong scope or history, unsupported versions, invalid bounds,
    /// and checkpoints outside retained replay.
    pub fn resume_after(
        self,
        authorized: AuthorizedDryerInputScope,
        after: Option<DryerInputCursor>,
    ) -> Result<u64, DryerReplayError> {
        if (self.reader, self.scope) != (authorized.reader(), authorized.scope()) {
            return Err(DryerReplayError::WrongScope);
        }
        let position = match after {
            Some(cursor) => self.check_cursor(cursor)?,
            None => 0,
        };
        if self.floor > self.tail {
            return Err(DryerReplayError::Gap);
        }
        if position < self.floor {
            return Err(DryerReplayError::Expired);
        }
        if position > self.tail {
            return Err(DryerReplayError::Ahead);
        }
        Ok(position)
    }

    fn check_cursor(self, cursor: DryerInputCursor) -> Result<u64, DryerReplayError> {
        if (cursor.reader, cursor.scope) != (self.reader, self.scope) {
            return Err(DryerReplayError::WrongScope);
        }
        if cursor.version != VERSION {
            return Err(DryerReplayError::CursorVersion(cursor.version));
        }
        if (cursor.history, cursor.timeline) != (self.history, self.timeline) {
            return Err(DryerReplayError::DifferentHistory);
        }
        Ok(cursor.position)
    }
}

/// A whole checked prefix, containing only authorized pairs.
#[derive(Debug, Clone, PartialEq)]
pub struct DryerInputPage {
    inputs: Vec<CommittedDryerInput>,
    next: DryerInputCursor,
    more: bool,
}

impl DryerInputPage {
    /// Check a bounded contiguous prefix. Call only after establishing capture
    /// coverage and reading the window and rows from the same owner snapshot.
    ///
    /// # Errors
    /// Refuses invalid checkpoints, unsupported inputs, missing positions,
    /// duplicate identities in the page and inputs outside the binding or interval.
    pub fn checked(
        authorized: AuthorizedDryerInputScope,
        window: DryerInputWindow,
        after: Option<DryerInputCursor>,
        limit: NonZeroU32,
        inputs: Vec<CommittedDryerInput>,
    ) -> Result<Self, DryerReplayError> {
        let start = window.resume_after(authorized, after)?;
        let Ok(count) = u32::try_from(inputs.len()) else {
            return Err(DryerReplayError::Gap);
        };
        let count = u64::from(count);
        if count > (window.tail - start).min(u64::from(limit.get()))
            || (count == 0 && start != window.tail)
        {
            return Err(DryerReplayError::Gap);
        }
        check_inputs(window.scope, start, &inputs)?;
        let position = start + count;
        Ok(Self {
            inputs,
            next: DryerInputCursor {
                version: VERSION,
                reader: window.reader,
                scope: window.scope,
                history: window.history,
                timeline: window.timeline,
                position,
            },
            more: position < window.tail,
        })
    }

    /// Validated projections in scoped commit order, not observation order.
    #[must_use]
    pub fn inputs(&self) -> &[CommittedDryerInput] {
        &self.inputs
    }

    /// Checkpoint to commit with Filament's durable handling of these inputs.
    #[must_use]
    pub fn next(&self) -> DryerInputCursor {
        self.next
    }

    /// Whether this read snapshot has more inputs after the delivered prefix.
    #[must_use]
    pub fn more(&self) -> bool {
        self.more
    }
}

fn check_inputs(
    scope: DryerInputScope,
    mut position: u64,
    inputs: &[CommittedDryerInput],
) -> Result<(), DryerReplayError> {
    let mut seen = HashSet::with_capacity(inputs.len());
    for row in inputs {
        position += 1; // The page length was bounded by tail - start.
        if row.version != VERSION {
            return Err(DryerReplayError::InputVersion(row.version));
        }
        if row.input.binding() != scope.binding() || !scope.contains(row.input.observed_at()) {
            return Err(DryerReplayError::WrongScope);
        }
        if row.position != position || !seen.insert(row.input.id()) {
            return Err(DryerReplayError::Gap);
        }
    }
    Ok(())
}

/// Observations' read-only recovery port for the registered Filament detector.
pub trait DryerInputReplay: Send + Sync {
    /// Read immutable, unreduced pairs only. Verify the grant before lookup;
    /// a break in required capture coverage returns `Gap`, never an outage
    /// input or a caught-up page.
    ///
    /// # Errors
    /// Refuses unauthorized readers, unavailable or incomplete recovery state,
    /// or a checkpoint that cannot safely resume.
    fn catch_up<'a>(
        &'a self,
        grant: &'a DryerInputGrant,
        after: Option<DryerInputCursor>,
        limit: NonZeroU32,
    ) -> Pin<Box<dyn Future<Output = Result<DryerInputPage, DryerReplayError>> + Send + 'a>>;
}
