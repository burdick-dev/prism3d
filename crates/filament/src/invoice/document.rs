//! The text of a file, as lines a parser reads: a PDF's text runs, or a saved email's headers,
//! body text and attached PDFs.

use chrono::NaiveDate;
use mail_parser::MessageParser;

use super::Refusal;

/// A saved email, as a parser reads it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Email {
    /// The sender's address, in lower case.
    pub from: String,
    pub subject: String,
    /// The day it was sent, in the sender's own offset.
    pub sent_on: Option<NaiveDate>,
    /// The body as text, one trimmed line each, with blank lines left out.
    pub lines: Vec<String>,
    /// Each attached PDF.
    pub pdfs: Vec<Vec<u8>>,
}

pub fn is_pdf(file: &[u8]) -> bool {
    file.starts_with(b"%PDF-")
}

/// PNG, JPEG, GIF, WebP and HEIC, by their first bytes.
pub fn is_image(file: &[u8]) -> bool {
    let heic = file.len() > 12
        && &file[4..8] == b"ftyp"
        && [b"heic", b"heix", b"mif1", b"heif"]
            .contains(&&file[8..12].try_into().unwrap_or([0; 4]));
    file.starts_with(b"\x89PNG")
        || file.starts_with(b"\xFF\xD8\xFF")
        || file.starts_with(b"GIF8")
        || (file.starts_with(b"RIFF") && file.get(8..12) == Some(b"WEBP"))
        || heic
}

/// The most pages, and the most text, read from one PDF: far more than any invoice has, and a
/// bound on a file whose pages all draw one large shared stream.
const MAX_PAGES: usize = 200;
const MAX_TEXT: usize = 4 * 1024 * 1024;

/// Each text run of every page of the PDF `file`, trimmed, in the order the PDF draws them.
/// Refuses a PDF that does not open, or has more pages or text than [`MAX_PAGES`] and [`MAX_TEXT`].
pub fn pdf_lines(file: &[u8]) -> Result<Vec<String>, Refusal> {
    let document = lopdf::Document::load_mem(file).map_err(|_| Refusal::Unreadable)?;
    let pages: Vec<u32> = document.get_pages().keys().copied().collect();
    if pages.len() > MAX_PAGES {
        return Err(Refusal::Unreadable);
    }
    let mut text = String::new();
    for page in pages {
        let page_text = document
            .extract_text(&[page])
            .map_err(|_| Refusal::Unreadable)?;
        if text.len() + page_text.len() > MAX_TEXT {
            return Err(Refusal::Unreadable);
        }
        text.push_str(&page_text);
    }
    Ok(lines(&text))
}

/// `file` as a saved email, when it is one: it starts with a header and has a sender.
pub fn email(file: &[u8]) -> Option<Email> {
    if !starts_with_header(file) {
        return None;
    }
    let message = MessageParser::default().parse(file)?;
    let from = message.from()?.first()?.address()?.to_lowercase();
    let sent_on = message.date().and_then(|date| {
        NaiveDate::from_ymd_opt(date.year.into(), date.month.into(), date.day.into())
    });
    let body = message.body_text(0).unwrap_or_default();
    let pdfs = message
        .attachments()
        .filter(|part| part.is_content_type("application", "pdf"))
        .map(|part| part.decoded().into_owned())
        .collect();
    Some(Email {
        from,
        subject: message.subject().unwrap_or_default().to_string(),
        sent_on,
        lines: lines(&body),
        pdfs,
    })
}

/// Whether `file` starts as an email does, with a header such as `From:`: a name of printable
/// characters other than a colon or space (RFC 5322), then a colon.
fn starts_with_header(file: &[u8]) -> bool {
    let first = file.split(|byte| *byte == b'\n').next().unwrap_or_default();
    let Some(colon) = first.iter().position(|byte| *byte == b':') else {
        return false;
    };
    colon > 0 && first[..colon].iter().all(|byte| byte.is_ascii_graphic())
}

/// `text`'s lines, trimmed, with spaces inside each squashed to one and blank lines left out.
pub fn lines(text: &str) -> Vec<String> {
    text.lines()
        .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|line| !line.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::email;
    use super::is_image;

    #[test]
    fn images_are_known_by_their_first_bytes() {
        assert!(is_image(b"\xFF\xD8\xFF\xE0 jpeg"));
        assert!(is_image(b"GIF89a"));
        assert!(is_image(b"RIFF\0\0\0\0WEBPVP8 "));
        assert!(is_image(b"\0\0\0\x18ftypheic\0\0\0\0"));
        assert!(!is_image(b"\0\0\0\x18ftypisom\0\0\0\0"));
        assert!(!is_image(b"RIFF\0\0\0\0WAVE"));
    }

    #[test]
    fn a_file_is_an_email_only_when_it_starts_with_a_header_and_has_a_sender() {
        assert_eq!(email(b"just words, no header"), None);
        assert_eq!(email(b": no name\r\n"), None);
        assert_eq!(email(b"not a header: here\r\n"), None);
        let custom = email(b"X_Custom: 1\r\nFrom: a@b.example\r\n\r\nHi").expect("email");
        assert_eq!(custom.from, "a@b.example");
        assert_eq!(email(b"Subject: no sender\r\n\r\nHello"), None);
        let read = email(b"From: a@b.example\r\nSubject: Hi\r\n\r\nHello\r\n\r\n  there  you ")
            .expect("email");
        assert_eq!(read.lines, ["Hello", "there you"]);
        assert_eq!(read.sent_on, None);
    }
}
