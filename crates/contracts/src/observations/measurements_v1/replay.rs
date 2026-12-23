use std::{collections::HashSet, future::Future, num::NonZeroU32, pin::Pin};

use crate::ids::uuid_id;

use super::{BindingScope, HistoryGrant, Observation, ReadError, VERSION};

uuid_id!(
    /// Identifies this installation's measurement history.
    HistoryId
);
uuid_id!(
    /// Rotated on divergent restore, not ordinary restart or source reconnect.
    Timeline
);

/// Durable checkpoint scoped to one binding and restore timeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cursor {
    pub version: u16,
    pub scope: BindingScope,
    pub history: HistoryId,
    pub timeline: Timeline,
    pub position: u64,
}

/// Positions are consecutive *within this exact scope*, not positions in a
/// shared series with unauthorized rows filtered out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReplayWindow {
    pub scope: BindingScope,
    pub history: HistoryId,
    pub timeline: Timeline,
    /// Greatest pruned position, or zero before pruning.
    pub floor: u64,
    pub tail: u64,
}

/// One unreduced observation at its binding-visible committed position.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CommittedInput {
    pub position: u64,
    pub version: u16,
    pub observation: Observation,
}

/// Replay failures never advance the checkpoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ReplayError {
    #[error(transparent)]
    Read(#[from] ReadError),
    #[error("the checkpoint does not belong to the authorized binding")]
    WrongScope,
    #[error("the checkpoint belongs to another history or restore timeline")]
    DifferentHistory,
    #[error("the checkpoint is older than retained inputs")]
    Expired,
    #[error("required inputs are missing or the replay page is inconsistent")]
    Gap,
    #[error("the checkpoint is ahead of the committed tail")]
    Ahead,
    #[error("unsupported checkpoint version {0}")]
    CursorVersion(u16),
    #[error("unsupported input version {0}")]
    InputVersion(u16),
}

impl ReplayWindow {
    /// Validate the checkpoint against the same snapshot used to read rows.
    ///
    /// # Errors
    /// Refuses different scope/history, unsupported versions, expiry, or an
    /// invalid window or checkpoint. `None` starts at zero, not at the floor.
    pub fn resume_after(self, after: Option<Cursor>) -> Result<u64, ReplayError> {
        let position = match after {
            Some(cursor) if cursor.scope != self.scope => return Err(ReplayError::WrongScope),
            Some(cursor) if cursor.version != VERSION => {
                return Err(ReplayError::CursorVersion(cursor.version));
            }
            Some(cursor) if (cursor.history, cursor.timeline) != (self.history, self.timeline) => {
                return Err(ReplayError::DifferentHistory);
            }
            Some(cursor) => cursor.position,
            None => 0,
        };
        if self.floor > self.tail {
            return Err(ReplayError::Gap);
        }
        if position < self.floor {
            return Err(ReplayError::Expired);
        }
        if position > self.tail {
            return Err(ReplayError::Ahead);
        }
        Ok(position)
    }
}

/// An entire checked prefix; callers cannot construct it from unchecked rows.
#[derive(Debug, Clone, PartialEq)]
pub struct ReplayPage {
    inputs: Vec<CommittedInput>,
    next: Cursor,
    more: bool,
}

impl ReplayPage {
    /// Check a contiguous prefix of the committed inputs. A healthy empty page
    /// is only valid at the tail. A short nonempty prefix is fine; no checkpoint
    /// advances past the last delivered input.
    ///
    /// # Errors
    /// Refuses invalid checkpoints, unsupported inputs, missing positions,
    /// duplicate identities in the page and inputs outside the binding.
    pub fn checked(
        authorized: BindingScope,
        window: ReplayWindow,
        after: Option<Cursor>,
        limit: NonZeroU32,
        inputs: Vec<CommittedInput>,
    ) -> Result<Self, ReplayError> {
        if window.scope != authorized {
            return Err(ReplayError::WrongScope);
        }
        let start = window.resume_after(after)?;
        // All supported usize widths fit in u64.
        let count = inputs.len() as u64;
        if count > (window.tail - start).min(u64::from(limit.get()))
            || (count == 0 && start != window.tail)
        {
            return Err(ReplayError::Gap);
        }
        check_inputs(window.scope, start, &inputs)?;
        Ok(Self {
            inputs,
            next: Cursor {
                version: VERSION,
                scope: window.scope,
                history: window.history,
                timeline: window.timeline,
                position: start + count,
            },
            more: start + count < window.tail,
        })
    }

    /// All validated inputs, in commit order.
    #[must_use]
    pub fn inputs(&self) -> &[CommittedInput] {
        &self.inputs
    }

    /// Checkpoint to commit only after durably handling the delivered inputs.
    #[must_use]
    pub fn next(&self) -> Cursor {
        self.next
    }

    /// Whether this snapshot contains more inputs after the delivered prefix.
    #[must_use]
    pub fn more(&self) -> bool {
        self.more
    }
}

fn check_inputs(
    scope: BindingScope,
    mut position: u64,
    inputs: &[CommittedInput],
) -> Result<(), ReplayError> {
    let mut seen = HashSet::with_capacity(inputs.len());
    for input in inputs {
        position += 1;
        let observation = input.observation;
        if observation.series != scope.series || !scope.contains(observation.observed_at) {
            return Err(ReplayError::WrongScope);
        }
        if input.version != VERSION {
            return Err(ReplayError::InputVersion(input.version));
        }
        if input.position != position || !seen.insert(observation.id) {
            return Err(ReplayError::Gap);
        }
    }
    Ok(())
}

/// Recoverable reading of committed inputs for an authorized consumer.
pub trait ReplayReader: Send + Sync {
    /// Read committed, unreduced inputs, not graph points or notices. A known
    /// break in input coverage returns `Gap`, never a page across that break.
    ///
    /// # Errors
    /// Fails on denied access, missing or unavailable integration, untrustworthy
    /// coverage, or a checkpoint that cannot resume in this history.
    fn catch_up<'a>(
        &'a self,
        grant: &'a HistoryGrant,
        after: Option<Cursor>,
        limit: NonZeroU32,
    ) -> Pin<Box<dyn Future<Output = Result<ReplayPage, ReplayError>> + Send + 'a>>;
}
