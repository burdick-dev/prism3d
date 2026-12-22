//! Why a label or place code could not be drawn.

use std::fmt;

/// Why a label or place code could not be drawn. Only a link that is too long is something the
/// deployment can change; the rest are faults to log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Undrawn {
    /// The link needs a QR code whose squares would be too small to scan. This is the link.
    LinkTooLong(String),
    /// The drawn template did not read as an SVG.
    Template(String),
    /// The template's outlines did not read as an SVG.
    Outlines(String),
    /// The PNG has no pixels to draw on.
    NoSize,
    /// The PNG could not be written.
    Png(String),
    /// The PDF could not be written.
    Pdf(String),
}

impl fmt::Display for Undrawn {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::LinkTooLong(link) => {
                write!(f, "the label's link is too long for its QR code: {link}")
            }
            Self::Template(why) => write!(f, "label template unreadable: {why}"),
            Self::Outlines(why) => write!(f, "label outlines unreadable: {why}"),
            Self::NoSize => f.write_str("label PNG has no size"),
            Self::Png(why) => write!(f, "label PNG failed: {why}"),
            Self::Pdf(why) => write!(f, "label PDF failed: {why}"),
        }
    }
}

impl std::error::Error for Undrawn {}
