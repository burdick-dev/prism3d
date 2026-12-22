//! Shared v1 replay mechanics. Each feed has its own persisted source ID.

use crate::ids::uuid_id;

uuid_id!(
    /// Unique per installation and feed; usage and material feeds must differ.
    FeedId
);
uuid_id!(
    /// Changes on divergent restore, never on an ordinary restart.
    HistoryGeneration
);

pub const VERSION: u16 = 1;
pub const PAGE_LIMIT: usize = 256;

/// Expected replay and read failures. No error advances a checkpoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ReadError {
    #[error("the caller has no access to the Machines read")]
    Forbidden,
    #[error("Machines cannot serve the read")]
    Unavailable,
    #[error("the cursor belongs to another source or history generation")]
    DifferentHistory,
    #[error("the cursor predates the retained history")]
    CursorExpired,
    #[error("the cursor is ahead of the tail or the page is inconsistent")]
    InvalidHistory,
    #[error("unsupported cursor version {0}")]
    UnsupportedCursorVersion(u16),
    #[error("unsupported record version {0}")]
    UnsupportedRecordVersion(u16),
}

/// Installation-local feed identity and its restoration generation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct History {
    pub source: FeedId,
    pub generation: HistoryGeneration,
}

/// Durable checkpoint in owner commit order, not observation time or a raw
/// Postgres sequence. Position 0 means no change has been consumed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cursor {
    pub version: u16,
    pub history: History,
    pub position: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReplayWindow {
    pub history: History,
    /// Greatest pruned position; readers at this checkpoint can still resume.
    pub floor: u64,
    /// Greatest committed position, including any pruned prefix.
    pub tail: u64,
}

impl ReplayWindow {
    /// Position from which to read the next page; never silently skips a gap.
    pub fn resume_after(self, after: Option<Cursor>) -> Result<u64, ReadError> {
        if self.floor > self.tail {
            return Err(ReadError::InvalidHistory);
        }
        let position = match after {
            Some(cursor) if cursor.version != VERSION => {
                return Err(ReadError::UnsupportedCursorVersion(cursor.version));
            }
            Some(cursor) if cursor.history != self.history => {
                return Err(ReadError::DifferentHistory);
            }
            Some(cursor) => cursor.position,
            None => 0,
        };
        if position < self.floor {
            return Err(ReadError::CursorExpired);
        }
        if position > self.tail {
            return Err(ReadError::InvalidHistory);
        }
        Ok(position)
    }
}

/// Validate a page before any facts can be consumed. The owner reads the window
/// and records from the same consistent snapshot.
pub(crate) fn check_page(
    window: ReplayWindow,
    after: Option<Cursor>,
    records: impl ExactSizeIterator<Item = (u64, u16)>,
) -> Result<Cursor, ReadError> {
    let start = window.resume_after(after)?;
    // PAGE_LIMIT is a small v1 constant that fits all supported usize and u64s.
    let expected = (window.tail - start).min(PAGE_LIMIT as u64);
    if u64::try_from(records.len()) != Ok(expected) {
        return Err(ReadError::InvalidHistory);
    }
    let mut position = start;
    for (found, version) in records {
        position += 1;
        if found != position {
            return Err(ReadError::InvalidHistory);
        }
        if version != VERSION {
            return Err(ReadError::UnsupportedRecordVersion(version));
        }
    }
    Ok(Cursor {
        version: VERSION,
        history: window.history,
        position,
    })
}
