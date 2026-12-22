//! Importing spools (#123, step 8): reading a file exported from another app into spools Prism3D
//! can add. The file is a Spoolman export or a 3D Filament Profiles export, as CSV or JSON. [`read`]
//! reads the file; [`plan`] works out what importing it would do, against the catalog and what you
//! already have, without storing anything.

pub mod commit;
mod filament_profiles;
pub mod plan;
mod record;
mod rows;
mod spoolman;

use std::collections::HashMap;
use std::fmt;

use serde::Deserialize;
use serde::Serialize;

pub use record::ImportedSpool;
pub use rows::MAX_FILE;
pub use rows::MAX_SPOOLS;

/// The app a file was exported from. The person says which; the reader does not guess it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    /// Spoolman's `GET /api/v1/export/spools`, as CSV or JSON.
    Spoolman,
    /// 3D Filament Profiles' My Spools export, as CSV or JSON.
    FilamentProfiles,
}

impl Source {
    /// The app's name, as a person reads it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Spoolman => "Spoolman",
            Self::FilamentProfiles => "3D Filament Profiles",
        }
    }
}

/// Why a file was not read, in words a person can act on, naming the row when one row is at
/// fault.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refused {
    fault: Fault,
    words: String,
}

/// What is wrong with a refused file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    /// The file is larger than an export can be.
    TooLarge,
    /// The file holds nothing.
    Empty,
    /// The JSON is not a list of spools.
    NotAList,
    /// The file lacks the columns the source's export has.
    NotThisExport,
    /// The file lists more spools than one import takes.
    TooManySpools,
    /// A row or one of its values does not read.
    Row,
}

impl Refused {
    /// A refusal of one row or value.
    pub(crate) fn new(words: impl Into<String>) -> Self {
        Self::of(Fault::Row, words)
    }

    pub(crate) fn of(fault: Fault, words: impl Into<String>) -> Self {
        Self {
            fault,
            words: words.into(),
        }
    }

    /// What is wrong with the file.
    pub fn fault(&self) -> Fault {
        self.fault
    }

    /// The words.
    pub fn message(&self) -> &str {
        &self.words
    }
}

impl fmt::Display for Refused {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.words)
    }
}

impl std::error::Error for Refused {}

/// Every spool in `file`, an export from `source`, in the order the file lists them. A file whose
/// first character other than a space is `[` or `{` is read as JSON, and any other as CSV.
/// Refuses a file that is not an export from `source`, a row with a number, date or color that
/// does not read, and two rows with the same id, in words that name the rows.
pub fn read(source: Source, file: &[u8]) -> Result<Vec<ImportedSpool>, Refused> {
    let table = rows::Table::read(file, source)?;
    let places: Vec<String> = table.rows.iter().map(|row| row.place.clone()).collect();
    let spools = match source {
        Source::Spoolman => spoolman::spools(table),
        Source::FilamentProfiles => filament_profiles::spools(table),
    }?;
    once(&spools, &places)?;
    Ok(spools)
}

/// Refuses spools that repeat an id, naming the first two rows that have it, at `places`. The
/// import's choices and its record of what it added go by id, so each spool needs its own.
fn once(spools: &[ImportedSpool], places: &[String]) -> Result<(), Refused> {
    let mut seen = HashMap::new();
    for (at, spool) in spools.iter().enumerate() {
        if let Some(first) = seen.insert(spool.source_id.as_str(), at) {
            return Err(Refused::new(format!(
                "{} and {} have the same id, {}. Each spool in the file needs its own.",
                places[first], places[at], spool.source_id
            )));
        }
    }
    Ok(())
}
