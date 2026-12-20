//! Reading an invoice with the person's chosen model, when no parser reads it ([ADR 0026],
//! [ADR 0027]). [`content`] is what the model is sent: a document's text, or the file itself only
//! when it has none, and a photo shrunk to a size every provider takes. The model answers in
//! [`schema`]'s shape, which [`Found::invoice`] turns into the [`Invoice`] a parser would give.
//!
//! [ADR 0026]: ../../../../docs/adr/0026-spools-from-invoices.md
//! [ADR 0027]: ../../../../docs/adr/0027-one-ai-provider.md

mod found;
mod photo;
mod schema;

pub use found::Found;
pub use found::FoundFilament;
pub use found::FoundLine;
pub use found::Nothing;
pub use schema::INSTRUCTIONS;
pub use schema::schema;

use super::MAX_FILE;
use super::Refusal;
use super::document;
use super::pdf_text;

/// The most text sent from one document: far more than an invoice has.
const MOST_TEXT: usize = 200 * 1024;

/// What a model is sent for one file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Content {
    /// A PDF's or an email's text, one line each.
    Text(String),
    /// A photo, as a provider takes it: `media_type` such as `image/jpeg`.
    Image {
        media_type: &'static str,
        data: Vec<u8>,
    },
    /// A PDF with no text, such as a scan, sent as it is.
    Pdf(Vec<u8>),
}

/// What a model is sent for `file`: a photo, shrunk when it is large; a PDF's text, or the PDF
/// when it has none; an email's sender, subject, date, body and attached PDFs' text. Refuses what
/// [`super::read`] refuses.
pub fn content(file: &[u8]) -> Result<Content, Refusal> {
    if file.len() > MAX_FILE {
        return Err(Refusal::TooLarge);
    }
    if document::is_image(file) {
        return Ok(photo::sent(file));
    }
    if document::is_pdf(file) {
        let lines = pdf_text::lines(file)?;
        return Ok(text_or(&lines, || Content::Pdf(file.to_vec())));
    }
    let email = document::email(file).ok_or(Refusal::NotSupported)?;
    Ok(email_content(&email))
}

fn email_content(email: &document::Email) -> Content {
    let mut lines = vec![format!("From: {}", email.from)];
    lines.push(format!("Subject: {}", email.subject));
    if let Some(sent_on) = email.sent_on {
        lines.push(format!("Date: {sent_on}"));
    }
    lines.extend(email.lines.iter().cloned());
    for attached in &email.pdfs {
        lines.extend(pdf_text::lines(attached).unwrap_or_default());
    }
    Content::Text(capped(&lines))
}

/// `lines` as text, or `otherwise` when there is none.
fn text_or(lines: &[String], otherwise: impl FnOnce() -> Content) -> Content {
    match lines.is_empty() {
        true => otherwise(),
        false => Content::Text(capped(lines)),
    }
}

/// `lines`, one each, no longer than [`MOST_TEXT`], cut at a character.
fn capped(lines: &[String]) -> String {
    let mut text = lines.join("\n");
    if text.len() > MOST_TEXT {
        let mut end = MOST_TEXT;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
    }
    text
}

#[cfg(test)]
mod tests;
