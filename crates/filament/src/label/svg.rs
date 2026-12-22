//! The Classic 40 × 30 mm template, drawn on a 320 × 240 grid of 203 dpi printer dots (Figma
//! 142:2160). Every length below is in dots. Text that does not fit ends in an ellipsis.

use std::fmt::Write;

use qrcode::Color as Module;
use qrcode::EcLevel;
use qrcode::QrCode;
use ttf_parser::Face;

use super::Label;
use super::Undrawn;
use super::render::FONTS;

pub(super) const WIDTH: u32 = 320;
pub(super) const HEIGHT: u32 = 240;
/// The side margin as a whole number of dots, for the QR code's corner.
const SIDE_DOTS: u32 = 12;
// A u32 always fits an f64; `From` cannot be called in a constant.
const SIDE: f64 = SIDE_DOTS as f64;
const TOP: f64 = 10.0;
/// The bottom of the slots and the QR code.
const BOTTOM_DOTS: u32 = 230;
const BOTTOM: f64 = BOTTOM_DOTS as f64;
const GAP: f64 = 4.0;
/// The largest square the QR code may fill.
const QR_BOX: u32 = 92;
/// Figtree's ascent, and its normal line height, as fractions of the font size.
const ASCENT: f64 = 0.95;
const LINE: f64 = 1.2;
/// The space between a slot's name and its value.
const SLOT_GAP: f64 = 6.0;

#[derive(Clone, Copy)]
pub(super) enum Weight {
    Regular = 0,
    SemiBold = 1,
    Bold = 2,
}

/// A size in dots and a weight of Figtree.
#[derive(Clone, Copy)]
pub(super) struct Font(pub(super) f64, pub(super) Weight);

const BRAND: Font = Font(18.0, Weight::Bold);
const CODE: Font = Font(22.0, Weight::Bold);
const BAR: Font = Font(18.0, Weight::Bold);
const NAME: Font = Font(22.0, Weight::SemiBold);
const RGB: Font = Font(14.0, Weight::Regular);
const SLOT: Font = Font(13.0, Weight::Regular);
const VALUE: Font = Font(13.0, Weight::SemiBold);

impl Font {
    fn css_weight(self) -> u16 {
        match self.1 {
            Weight::Regular => 400,
            Weight::SemiBold => 600,
            Weight::Bold => 700,
        }
    }

    pub(super) fn line(self) -> f64 {
        self.0 * LINE
    }

    pub(super) fn ascent(self) -> f64 {
        self.0 * ASCENT
    }
}

/// Where a piece of text is anchored, and in which ink.
#[derive(Clone, Copy)]
pub(super) enum Ink {
    /// Black, starting at its point.
    Start,
    /// Black, ending at its point.
    End,
    /// White, starting at its point, on the material bar.
    OnBar,
    /// Black, starting at its point, its letters spaced 6% of the size apart, as a caption.
    Caption,
}

/// A white 40 × 30 mm page of 320 × 240 dots, waiting for its drawing and `</svg>`.
pub(super) fn page() -> String {
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"40mm\" height=\"30mm\" \
         viewBox=\"0 0 {WIDTH} {HEIGHT}\" font-family=\"Figtree\">\
         <rect width=\"{WIDTH}\" height=\"{HEIGHT}\" fill=\"#fff\"/>"
    )
}

/// The label as an SVG 40 mm wide and 30 mm high, its text still text. A link too long for a QR
/// code the printer can draw sharply is an error: a label must never print without its code.
pub fn svg(label: &Label) -> Result<String, Undrawn> {
    let mut out = page();
    let inner = f64::from(WIDTH) - 2.0 * SIDE;
    top(&mut out, label, inner);
    // The material bar: black, with white text, 3 dots above and below and 6 to the side.
    let bar = TOP + CODE.line() + GAP;
    let bar_height = BAR.line() + 6.0;
    let _ = write!(
        out,
        "<rect x=\"{SIDE}\" y=\"{bar}\" width=\"{inner}\" height=\"{bar_height}\"/>"
    );
    let material = fit(&label.material, BAR, inner - 12.0);
    let at = (SIDE + 6.0, bar + 3.0 + BAR.ascent());
    text(&mut out, at, BAR, &material, Ink::OnBar);
    color(&mut out, label, bar + bar_height + GAP, inner);
    let corner = (WIDTH - SIDE_DOTS, BOTTOM_DOTS);
    let qr_left = qr(&mut out, &label.link, QR_BOX, corner)?;
    slots(&mut out, label, qr_left - 8.0 - SIDE);
    out.push_str("</svg>");
    Ok(out)
}

/// The brand, and the spool's code on the right, centered on the code's line.
fn top(out: &mut String, label: &Label, inner: f64) {
    let mut room = inner;
    if let Some(code) = label.code.as_deref() {
        text(
            out,
            (SIDE + inner, TOP + CODE.ascent()),
            CODE,
            code,
            Ink::End,
        );
        room -= measure(code, CODE) + 8.0;
    }
    let brand_top = TOP + (CODE.line() - BRAND.line()) / 2.0;
    let brand = fit(&label.brand, BRAND, room);
    text(
        out,
        (SIDE, brand_top + BRAND.ascent()),
        BRAND,
        &brand,
        Ink::Start,
    );
}

/// The color's name, and its hex or RGB numbers on the right, on one baseline.
fn color(out: &mut String, label: &Label, line_top: f64, inner: f64) {
    let baseline = line_top + NAME.ascent();
    let mut room = inner;
    if let Some(rgb) = &label.rgb {
        text(out, (SIDE + inner, baseline), RGB, rgb, Ink::End);
        room -= measure(rgb, RGB) + 8.0;
    }
    let name = fit(&label.color, NAME, room);
    text(out, (SIDE, baseline), NAME, &name, Ink::Start);
}

/// The four slots, bottom-aligned, 2 dots apart: each name in a column as wide as this label's
/// widest name, then its value in the rest of `room`. The column takes at most half of `room`, so
/// a value always has space; only a name wider than that is cut.
fn slots(out: &mut String, label: &Label, room: f64) {
    let first = BOTTOM - 4.0 * SLOT.line() - 3.0 * 2.0;
    let widest = label
        .slots
        .iter()
        .map(|(name, _)| measure(name, SLOT))
        .fold(0.0, f64::max);
    let column = widest.min(room / 2.0);
    let value_x = SIDE + column + SLOT_GAP;
    for (row, (name, value)) in (0_u32..).zip(&label.slots) {
        let baseline = first + f64::from(row) * (SLOT.line() + 2.0) + SLOT.ascent();
        let name = fit(name, SLOT, column);
        text(out, (SIDE, baseline), SLOT, &name, Ink::Start);
        let value = fit(value, VALUE, room - column - SLOT_GAP);
        text(out, (value_x, baseline), VALUE, &value, Ink::Start);
    }
}

/// The QR code for `link`, as large as fits a square of `room` dots whose bottom right corner is
/// `corner`, each square a whole number of dots across and starting on a whole dot. Returns its
/// left edge, or an error when the squares would be under two dots (0.25 mm), too small for a
/// phone to read off a thermal print.
pub(super) fn qr(
    out: &mut String,
    link: &str,
    room: u32,
    corner: (u32, u32),
) -> Result<f64, Undrawn> {
    let too_long = || Undrawn::LinkTooLong(link.to_owned());
    let code = QrCode::with_error_correction_level(link, EcLevel::M)
        .map_err(|_too_much_data| too_long())?;
    let modules = u32::try_from(code.width()).unwrap_or(u32::MAX).max(1);
    let dot = room / modules;
    if dot < 2 {
        return Err(too_long());
    }
    let size = modules * dot;
    let left = corner.0 - size;
    let top = corner.1 - size;
    let colors = code.to_colors();
    let mut path = String::new();
    for (row, line) in (0_u32..).zip(colors.chunks(modules as usize)) {
        let y = top + row * dot;
        for (start, squares) in dark_runs(line) {
            let x = left + start * dot;
            let run = squares * dot;
            let _ = write!(path, "M{x} {y}h{run}v{dot}h-{run}z");
        }
    }
    let _ = write!(out, "<path d=\"{path}\" shape-rendering=\"crispEdges\"/>");
    Ok(f64::from(left))
}

/// Each unbroken run of dark squares in one row of a QR code: where it starts, and how many
/// squares long it is.
fn dark_runs(line: &[Module]) -> impl Iterator<Item = (u32, u32)> {
    let mut next = 0_u32;
    line.chunk_by(|left, right| left == right)
        .filter_map(move |run| {
            // A QR code is at most 177 squares across.
            let squares = u32::try_from(run.len()).unwrap_or(u32::MAX);
            let start = next;
            next = next.saturating_add(squares);
            (run.first() == Some(&Module::Dark)).then_some((start, squares))
        })
}

pub(super) fn text(out: &mut String, at: (f64, f64), font: Font, content: &str, ink: Ink) {
    if content.is_empty() {
        return;
    }
    let caption = format!(" letter-spacing=\"{:.2}\"", font.0 * 0.06);
    let (fill, anchor) = match ink {
        Ink::Start => ("#000", ""),
        Ink::End => ("#000", " text-anchor=\"end\""),
        Ink::OnBar => ("#fff", ""),
        Ink::Caption => ("#000", caption.as_str()),
    };
    let _ = write!(
        out,
        "<text x=\"{:.2}\" y=\"{:.2}\" font-size=\"{}\" font-weight=\"{}\" fill=\"{fill}\"{anchor}>{}</text>",
        at.0,
        at.1,
        font.0,
        font.css_weight(),
        escape(content)
    );
}

/// `content`, cut and ended with an ellipsis when it is wider than `room` dots.
pub(super) fn fit(content: &str, font: Font, room: f64) -> String {
    if measure(content, font) <= room {
        return content.to_string();
    }
    let mut kept: Vec<char> = content.chars().collect();
    while !kept.is_empty() {
        kept.pop();
        let cut = kept.iter().collect::<String>().trim_end().to_string() + "…";
        if measure(&cut, font) <= room {
            return cut;
        }
    }
    String::new()
}

/// How many dots wide `content` is in Figtree, from the glyphs' advances.
pub(super) fn measure(content: &str, font: Font) -> f64 {
    let Ok(face) = Face::parse(FONTS[font.1 as usize], 0) else {
        return 0.0;
    };
    let units: u32 = content
        .chars()
        .map(|c| {
            face.glyph_index(c)
                .and_then(|glyph| face.glyph_hor_advance(glyph))
                .map_or(0, u32::from)
        })
        .sum();
    f64::from(units) * font.0 / f64::from(face.units_per_em())
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}
