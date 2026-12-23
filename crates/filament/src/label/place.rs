//! Place codes, Classic 40 × 30 mm like a spool's label (Figma Place label 140:2001): the place's
//! kind and name across the top, and a QR code that opens the place's page bottom right, beside a
//! line saying so. Every length below is in printer dots, Figma's points times 4/3.

use super::Undrawn;
use super::svg::Font;
use super::svg::HEIGHT;
use super::svg::Ink;
use super::svg::WIDTH;
use super::svg::Weight;
use super::svg::fit;
use super::svg::measure;
use super::svg::page;
use super::svg::qr;
use super::svg::text;

/// The padding as a whole number of dots, for the QR code's corner.
const PAD_DOTS: u32 = 16;
// A u32 always fits an f64; `From` cannot be called in a constant.
const PAD: f64 = PAD_DOTS as f64;
const GAP: f64 = 5.0;
/// The space between the help text and the QR code.
const BESIDE: f64 = 16.0;
/// The largest square the QR code may fill.
const QR_BOX: u32 = 144;
const KIND: Font = Font(15.0, Weight::SemiBold);
const NAME: Font = Font(27.0, Weight::Bold);
const HELP: Font = Font(16.0, Weight::Regular);
const HELP_LINE: f64 = 21.0;
const HELP_TEXT: &str = "Scan with a phone camera to open this place.";

/// Everything printed on a place code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlaceLabel {
    /// `SHELF`, `CABINET`, `DRYER`, `AMS`, `EXTERNAL HOLDER` or `USED UP`.
    pub kind: String,
    /// The place as its page names it, such as `Cube shelf`.
    pub name: String,
    /// The place's page, which the QR code opens.
    pub link: String,
}

impl PlaceLabel {
    /// The code for a place of `kind`, as the database stores it, named `name`.
    pub fn new(kind: &str, name: &str, link: String) -> Self {
        let kind = match kind {
            "used" => "USED UP".to_string(),
            "external" => "EXTERNAL HOLDER".to_string(),
            other => other.to_uppercase(),
        };
        Self {
            kind,
            name: name.to_string(),
            link,
        }
    }

    /// The code as an SVG 40 mm wide and 30 mm high, its text still text. A link too long for a
    /// sharp QR code is an error, as on every label.
    pub fn svg(&self) -> Result<String, Undrawn> {
        let mut out = page();
        let inner = f64::from(WIDTH) - 2.0 * PAD;
        let kind = fit(&self.kind, KIND, inner);
        text(
            &mut out,
            (PAD, PAD + KIND.ascent()),
            KIND,
            &kind,
            Ink::Caption,
        );
        let name_top = PAD + KIND.line() + GAP;
        let name = fit(&self.name, NAME, inner);
        text(
            &mut out,
            (PAD, name_top + NAME.ascent()),
            NAME,
            &name,
            Ink::Start,
        );
        let row = name_top + NAME.line() + GAP;
        let corner = (WIDTH - PAD_DOTS, HEIGHT - PAD_DOTS);
        let qr_left = qr(&mut out, &self.link, QR_BOX, corner)?;
        let lines = wrap(HELP_TEXT, qr_left - BESIDE - PAD);
        for (at, line) in (0_u32..).zip(&lines) {
            let baseline = row + f64::from(at) * HELP_LINE + HELP.ascent();
            text(&mut out, (PAD, baseline), HELP, line, Ink::Start);
        }
        out.push_str("</svg>");
        Ok(out)
    }
}

/// `content` broken between words into lines no wider than `room` dots.
fn wrap(content: &str, room: f64) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for word in content.split_whitespace() {
        let longer = lines.last().map(|line| format!("{line} {word}"));
        match longer {
            Some(longer) if measure(&longer, HELP) <= room => {
                if let Some(last) = lines.last_mut() {
                    *last = longer;
                }
            }
            _ => lines.push(word.to_string()),
        }
    }
    lines
}
