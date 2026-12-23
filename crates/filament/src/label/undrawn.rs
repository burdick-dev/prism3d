//! Why a label or place code could not be drawn.

use std::fmt::Display;

/// Why a label or place code could not be drawn. Only a link that is too long is something the
/// deployment can change; the rest are faults to log.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Undrawn {
    /// The link needs a QR code whose squares would be too small to scan. This is the link.
    #[error("the label's link is too long for its QR code: {0}")]
    LinkTooLong(String),
    /// The drawn template did not read as an SVG.
    #[error("label template unreadable: {0}")]
    Template(String),
    /// The template's outlines did not read as an SVG.
    #[error("label outlines unreadable: {0}")]
    Outlines(String),
    /// The PNG has no pixels to draw on.
    #[error("label PNG has no size")]
    NoSize,
    /// The PNG could not be written.
    #[error("label PNG failed: {0}")]
    Png(String),
    /// The PDF could not be written.
    #[error("label PDF failed: {0}")]
    Pdf(String),
}

/// For `map_err`: a cause in its own words, for the variant that carries them.
pub(super) fn words(cause: impl Display) -> String {
    cause.to_string()
}
