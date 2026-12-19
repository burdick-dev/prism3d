//! Reading a seller's invoice or order email into the lines it bought ([ADR 0026]). A file is a
//! PDF, a saved email (`.eml`) or an image. A parser for each eligible vendor reads its PDF or
//! email exactly; [`read`] says which kind of file no parser read, so the caller can offer the AI
//! reader. [`review`] matches the lines to the catalog and works out each spool's price.
//!
//! [ADR 0026]: ../../../../docs/adr/0026-spools-from-invoices.md

mod bambu;
mod document;
mod money;
mod pdf_text;
mod review;
mod variant;

use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::Serialize;

pub use review::LineReview;
pub use review::Match;
pub use review::Order;
pub use review::Review;
pub use review::review;

use crate::spool::BoughtAs;

/// The largest file read: a long invoice PDF with its pictures.
pub const MAX_FILE: usize = 16 * 1024 * 1024;

/// The most a line may buy. A larger quantity is not a purchase a person reviews, and keeps
/// every count well inside a `u32`.
pub const MAX_QUANTITY: u32 = 9_999;

/// `text` as a line's quantity: 1 to [`MAX_QUANTITY`].
fn quantity(text: &str) -> Option<u32> {
    text.trim()
        .parse()
        .ok()
        .filter(|quantity| (1..=MAX_QUANTITY).contains(quantity))
}

/// A vendor with a parser.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Vendor {
    BambuLab,
}

impl Vendor {
    /// The vendor's name, as a person reads it and as a spool's Purchased from keeps it.
    pub fn name(self) -> &'static str {
        match self {
            Self::BambuLab => "Bambu Lab",
        }
    }
}

/// A purchase as its invoice or order email gives it.
#[derive(Debug, Clone, PartialEq)]
pub struct Invoice {
    pub vendor: Vendor,
    pub order_number: Option<String>,
    /// When the order was placed, when the file says.
    pub order_date: Option<NaiveDate>,
    pub invoice_date: Option<NaiveDate>,
    /// The currency's code, such as `USD`, when the file makes it plain.
    pub currency: Option<String>,
    pub lines: Vec<Line>,
}

/// One line of a purchase.
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    /// The product as written, such as `PETG-CF`.
    pub name: String,
    /// The variant as written, such as `Titan Gray (31101) / Refill / 1 kg`.
    pub detail: Option<String>,
    pub sku: Option<String>,
    /// How many the line bought.
    pub quantity: u32,
    /// The line's total after its promotions and discounts, before tax and shipping.
    pub total: Decimal,
    /// A free gift.
    pub gift: bool,
    /// The filament the line names; `None` for a line that is not filament, such as a nozzle.
    pub filament: Option<Filament>,
}

/// The filament a line names.
#[derive(Debug, Clone, PartialEq)]
pub struct Filament {
    pub brand: String,
    /// The product, such as `PLA Basic`.
    pub product: String,
    /// The color's name, such as `Titan Gray`.
    pub color: String,
    /// The maker's code for the color, such as `31101`.
    pub code: Option<String>,
    pub bought_as: BoughtAs,
    /// The filament on one spool, in grams.
    pub net_grams: Decimal,
    /// Spools in one of what the line counts.
    pub pack: u32,
}

/// The kind of file no parser read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FileKind {
    Pdf,
    Email,
    Image,
}

/// Why a file was not read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Refusal {
    /// Larger than [`MAX_FILE`].
    TooLarge,
    /// Not a PDF, an image or a saved email.
    NotSupported,
    /// A PDF that does not open, such as a locked or broken one.
    Unreadable,
}

impl Refusal {
    /// Why, in words a person can act on.
    pub fn message(self) -> &'static str {
        match self {
            Self::TooLarge => "The file is larger than 16 MB.",
            Self::NotSupported => "This is not a PDF, an image or an email saved as .eml.",
            Self::Unreadable => "This PDF could not be opened.",
        }
    }
}

/// What reading a file found.
#[derive(Debug, Clone, PartialEq)]
pub enum Reading {
    Read(Invoice),
    /// A PDF, email or image that no parser reads.
    NoParser(FileKind),
}

/// Reads `file`: an invoice PDF, an email saved as `.eml`, or an image. Refuses a file that is
/// none of these, or a PDF or email that does not open.
pub fn read(file: &[u8]) -> Result<Reading, Refusal> {
    if file.len() > MAX_FILE {
        return Err(Refusal::TooLarge);
    }
    if document::is_image(file) {
        return Ok(Reading::NoParser(FileKind::Image));
    }
    if document::is_pdf(file) {
        let lines = pdf_text::lines(file)?;
        return Ok(bambu::from_pdf(&lines).map_or(Reading::NoParser(FileKind::Pdf), Reading::Read));
    }
    let email = document::email(file).ok_or(Refusal::NotSupported)?;
    Ok(from_email(&email))
}

/// The invoice in `email`'s body, or else in the first attached PDF that has one.
fn from_email(email: &document::Email) -> Reading {
    bambu::from_email(email)
        .or_else(|| {
            email.pdfs.iter().find_map(|attached| {
                let lines = pdf_text::lines(attached).ok()?;
                bambu::from_pdf(&lines)
            })
        })
        .map_or(Reading::NoParser(FileKind::Email), Reading::Read)
}
