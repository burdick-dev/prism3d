use std::num::{NonZeroU32, NonZeroU64};

use crate::host::identity_v1::ProfileId;
use crate::ids::uuid_id;

use super::InputError;

uuid_id!(
    /// Identity of a private upload, independent of shareable bytes.
    ArtifactId
);
uuid_id!(
    /// Identity of the project that owns the selected revision.
    ProjectId
);
uuid_id!(
    /// Identity of a single saved revision, never the latest file.
    RevisionId
);
uuid_id!(
    /// Projects' stable reference to the exact original, not a Storage credential.
    OriginalId
);
uuid_id!(
    /// Projects store identity, unique to an installation.
    StoreId
);
uuid_id!(
    /// Generation of Projects' hold history; changes on divergent restore.
    RestoreGeneration
);

/// History against which a hold or verified absence can be resolved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProjectsHistory {
    pub store: StoreId,
    pub generation: RestoreGeneration,
}

/// Exact saved input. Equal digests do not make two sources interchangeable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Artifact(ArtifactId),
    Revision {
        project: ProjectId,
        revision: RevisionId,
    },
}

/// Loose toolpath or the inspected plate number within the original package.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Plate {
    Loose,
    Numbered(NonZeroU32),
}

/// Selects an immutable input, not a filename, a queue record, or a snapshot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InputSelection {
    pub source: Source,
    pub plate: Plate,
}

/// Inspected format, not inferred from the file's name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputFormat {
    Gcode,
    Bgcode,
    Sliced3mf,
}

/// SHA-256 of the complete original bytes, not of a rebuilt export or plate list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sha256Digest(pub [u8; 32]);

/// Nonzero length of the original in bytes. Adapter limits apply separately.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ByteCount(pub NonZeroU64);

/// Descriptor of the exact original verified and resolved by Projects.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Original {
    pub id: OriginalId,
    pub digest: Sha256Digest,
    pub size: ByteCount,
    pub format: InputFormat,
}

/// Complete durable binding of an obligation. This is data, not a grant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BoundInput {
    pub history: ProjectsHistory,
    pub submitter: ProfileId,
    pub selection: InputSelection,
    pub original: Original,
}

impl BoundInput {
    /// Reject an old binding before disclosing a record or reporting absence.
    ///
    /// # Errors
    /// Returns `HistoryChanged` unless the supplied store and generation match.
    pub fn check_history(self, current: ProjectsHistory) -> Result<(), InputError> {
        if self.history == current {
            Ok(())
        } else {
            Err(InputError::HistoryChanged)
        }
    }

    /// Check the format/plate rule shared by all adapters before preparation.
    ///
    /// # Errors
    /// Rejects a loose package or a numbered plate in a loose file. An adapter
    /// also checks actual plate membership, verification and applicable limits.
    pub fn check_selection(self) -> Result<(), InputError> {
        match (self.selection.plate, self.original.format) {
            (Plate::Loose, InputFormat::Gcode | InputFormat::Bgcode)
            | (Plate::Numbered(_), InputFormat::Sliced3mf) => Ok(()),
            (Plate::Loose, InputFormat::Sliced3mf)
            | (Plate::Numbered(_), InputFormat::Gcode | InputFormat::Bgcode) => {
                Err(InputError::UnsupportedInput)
            }
        }
    }
}
