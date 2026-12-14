//! A spool's code: the five characters on its label and in its address, in place of the number
//! it is stored under. The filament service draws it (`spool_code()` in its migrations).

use std::fmt;

use serde::Deserialize;
use serde::Serialize;

/// A spool's code as a person types or scans it, in capitals, so `k7q2m` finds `K7Q2M`. It is
/// not checked: a code no spool has finds nothing.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(from = "String")]
pub struct SpoolCode(String);

impl From<String> for SpoolCode {
    fn from(code: String) -> Self {
        Self(code.trim().to_ascii_uppercase())
    }
}

impl From<&str> for SpoolCode {
    fn from(code: &str) -> Self {
        Self::from(code.to_string())
    }
}

impl SpoolCode {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::ops::Deref for SpoolCode {
    type Target = str;

    fn deref(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for SpoolCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
