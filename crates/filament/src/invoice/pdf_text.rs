//! A PDF's text, one line for each text object (`BT` … `ET`) in the order the pages draw them, as
//! a parser reads it. A font's `ToUnicode` map decodes its codes; a simple font without one is
//! read as WinAnsi, the encoding invoice generators use for the standard fonts.

use pdf::content::Op;
use pdf::content::TextDrawAdjusted;
use pdf::file::FileOptions;
use pdf::font::Font;
use pdf::font::ToUnicodeMap;
use pdf::object::MaybeRef;
use pdf::object::Page;
use pdf::object::Resolve;
use pdf::primitive::PdfString;

use super::Refusal;
use super::document::lines as trimmed;

/// The most pages, and the most text, read from one PDF: far more than any invoice has, and a
/// bound on a file whose pages all draw one large shared stream.
const MAX_PAGES: u32 = 200;
const MAX_TEXT: usize = 4 * 1024 * 1024;

/// A font in use, and the map that decodes its codes when it has one.
type InUse = (MaybeRef<Font>, Option<ToUnicodeMap>);

/// Each text object of every page of the PDF `file`, trimmed, with blank ones left out. Refuses
/// a PDF that does not open, or has more pages or text than [`MAX_PAGES`] and [`MAX_TEXT`].
pub fn lines(file: &[u8]) -> Result<Vec<String>, Refusal> {
    let file = FileOptions::uncached()
        .load(file.to_vec())
        .map_err(|_not_a_pdf| Refusal::Unreadable)?;
    if file.num_pages() > MAX_PAGES {
        return Err(Refusal::Unreadable);
    }
    let resolver = file.resolver();
    let mut text = String::new();
    for page in file.pages() {
        let page = page.map_err(|_broken_page| Refusal::Unreadable)?;
        page_text(&page, &resolver, &mut text)?;
    }
    Ok(trimmed(&text))
}

/// Adds `page`'s text to `text`, a line for each text object.
fn page_text(page: &Page, resolver: &impl Resolve, text: &mut String) -> Result<(), Refusal> {
    let Some(contents) = &page.contents else {
        return Ok(());
    };
    let resources = page
        .resources()
        .map_err(|_broken_page| Refusal::Unreadable)?;
    let operations = contents
        .operations(resolver)
        .map_err(|_broken_page| Refusal::Unreadable)?;
    let mut font: Option<InUse> = None;
    for operation in operations {
        match operation {
            Op::TextFont { name, .. } => {
                font = resources
                    .fonts
                    .get(&name)
                    .and_then(|font| font.load(resolver).ok())
                    .map(|font| in_use(font, resolver));
            }
            Op::TextDraw { text: drawn } => text.push_str(&decode(&drawn, font.as_ref())),
            Op::TextDrawAdjusted { array } => {
                text.extend(array.iter().filter_map(|part| match part {
                    TextDrawAdjusted::Text(drawn) => Some(decode(drawn, font.as_ref())),
                    TextDrawAdjusted::Spacing(_) => None,
                }))
            }
            Op::EndText => text.push('\n'),
            _ => {}
        }
        if text.len() > MAX_TEXT {
            return Err(Refusal::Unreadable);
        }
    }
    Ok(())
}

fn in_use(font: MaybeRef<Font>, resolver: &impl Resolve) -> InUse {
    let map = font.to_unicode(resolver).and_then(Result::ok);
    (font, map)
}

/// The text `drawn` shows in `font`.
fn decode(drawn: &PdfString, font: Option<&InUse>) -> String {
    let bytes = drawn.as_bytes();
    match font {
        Some((font, Some(map))) if font.is_cid() => bytes
            .chunks(2)
            .map(|pair| {
                let code = u16::from_be_bytes([pair[0], pair.get(1).copied().unwrap_or(0)]);
                map.get(code).unwrap_or_default().to_string()
            })
            .collect(),
        Some((_, Some(map))) => bytes
            .iter()
            .map(|byte| match map.get(u16::from(*byte)) {
                Some(text) => text.to_string(),
                None => win_ansi(*byte).to_string(),
            })
            .collect(),
        _ => bytes.iter().map(|byte| win_ansi(*byte)).collect(),
    }
}

/// The character WinAnsi gives `byte`: Latin-1, with the typographic marks in 0x80–0x9F.
fn win_ansi(byte: u8) -> char {
    const HIGH: [char; 32] = [
        '€', '\u{FFFD}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{FFFD}', 'Ž',
        '\u{FFFD}', '\u{FFFD}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ',
        '\u{FFFD}', 'ž', 'Ÿ',
    ];
    match byte {
        0x80..=0x9F => HIGH[usize::from(byte - 0x80)],
        _ => char::from(byte),
    }
}
