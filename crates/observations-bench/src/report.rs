//! The benchmark's results: lines of comma-separated values on standard output.

use std::fmt::Arguments;
use std::io::{self, Write};

use thiserror::Error;

/// Standard output did not take a line.
#[derive(Debug, Error)]
#[error("write the report")]
pub(crate) struct Error(#[from] io::Error);

/// Writes one line of the report.
pub(crate) fn line(line: Arguments<'_>) -> Result<(), Error> {
    writeln!(io::stdout().lock(), "{line}")?;
    Ok(())
}
