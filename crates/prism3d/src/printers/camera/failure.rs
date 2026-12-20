//! Why a camera could not be watched: a short code the viewer is told, and the detail the log
//! keeps, with the camera's address shown without its secrets.

use std::fmt::Display;

use url::Url;

use super::shown;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    Unreachable,
    Unsupported,
    /// The address answered with a web page rather than a stream.
    Page,
    /// A Bambu printer refused its camera's connection, as it does while LAN Mode Liveview is off.
    Liveview,
    /// The camera did not prove the saved printer's identity.
    Certificate,
}

impl Failure {
    pub fn code(self) -> &'static str {
        match self {
            Failure::Unreachable => "unreachable",
            Failure::Unsupported => "unsupported",
            Failure::Page => "page",
            Failure::Liveview => "liveview",
            Failure::Certificate => "certificate",
        }
    }
}

/// A failure and what caused it.
#[derive(Debug)]
pub struct Problem {
    pub failure: Failure,
    pub detail: String,
}

impl Problem {
    pub fn new(failure: Failure, detail: impl Display) -> Self {
        Self {
            failure,
            detail: detail.to_string(),
        }
    }

    /// Logs the problem with the camera at `url`, and gives the failure the viewer is told.
    pub fn logged(self, url: &Url) -> Failure {
        tracing::warn!(
            camera = %shown(url),
            failure = self.failure.code(),
            detail = %self.detail,
            "camera could not be watched"
        );
        self.failure
    }
}
