//! A drawn label or place code as a file: an SVG with its text turned into outlines, a 320 × 240
//! PNG with one pixel per printer dot, or a 40 × 30 mm PDF. All three come from the same
//! template, so they match (ADR 0017).

use std::sync::Arc;
use std::sync::OnceLock;

use resvg::tiny_skia::IntSize;
use resvg::tiny_skia::Pixmap;
use resvg::tiny_skia::Transform;
use svg2pdf::usvg::Options;
use svg2pdf::usvg::Tree;
use svg2pdf::usvg::WriteOptions;
use svg2pdf::usvg::fontdb::Database;

use super::Label;
use super::PlaceLabel;
use super::Undrawn;
use super::svg::svg;
use super::undrawn::words;

/// Figtree Regular, SemiBold and Bold (SIL Open Font License; `fonts/OFL.txt`).
pub(super) const FONTS: [&[u8]; 3] = [
    include_bytes!("../../fonts/Figtree-Regular.ttf"),
    include_bytes!("../../fonts/Figtree-SemiBold.ttf"),
    include_bytes!("../../fonts/Figtree-Bold.ttf"),
];

/// The label's printer dots across and down.
const DOTS: (u32, u32) = (320, 240);

/// A label's file type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Png,
    Svg,
    Pdf,
}

impl Format {
    /// `png`, `svg` or `pdf`.
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "png" => Some(Self::Png),
            "svg" => Some(Self::Svg),
            "pdf" => Some(Self::Pdf),
            _ => None,
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Svg => "svg",
            Self::Pdf => "pdf",
        }
    }

    pub fn content_type(self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Svg => "image/svg+xml",
            Self::Pdf => "application/pdf",
        }
    }
}

/// The label drawn as `format`.
pub fn render(label: &Label, format: Format) -> Result<Vec<u8>, Undrawn> {
    file(&svg(label)?, format)
}

/// The place code drawn as `format`.
pub fn render_place(label: &PlaceLabel, format: Format) -> Result<Vec<u8>, Undrawn> {
    file(&label.svg()?, format)
}

/// A drawn 40 × 30 mm template as `format`.
fn file(svg: &str, format: Format) -> Result<Vec<u8>, Undrawn> {
    let tree = Tree::from_str(svg, &options())
        .map_err(words)
        .map_err(Undrawn::Template)?;
    match format {
        Format::Svg | Format::Png => {
            let outlines = tree.to_string(&WriteOptions::default());
            if format == Format::Png {
                png(&outlines)
            } else {
                Ok(outlines.into_bytes())
            }
        }
        // usvg reads the template's millimeters as 96 dpi pixels, so the page uses 96 too.
        Format::Pdf => svg2pdf::to_pdf(
            &tree,
            svg2pdf::ConversionOptions::default(),
            svg2pdf::PageOptions { dpi: 96.0 },
        )
        .map_err(words)
        .map_err(Undrawn::Pdf),
    }
}

/// One pixel per printer dot, so the QR code's squares stay whole.
fn png(outlines: &str) -> Result<Vec<u8>, Undrawn> {
    // resvg uses its own usvg version. Only the geometry crosses this boundary, not a Tree
    // or a second set of fonts: the text is already outlines, and the default resolvers know none.
    let tree = resvg::usvg::Tree::from_str(
        outlines,
        &resvg::usvg::Options::default(),
        &resvg::usvg::Resolvers::default(),
    )
    .map_err(words)
    .map_err(Undrawn::Outlines)?;
    let mut pixmap = Pixmap::new(DOTS.0, DOTS.1).ok_or(Undrawn::NoSize)?;
    let size = tree.size();
    let dots = IntSize::from_wh(DOTS.0, DOTS.1)
        .ok_or(Undrawn::NoSize)?
        .to_size();
    let scale = Transform::from_scale(dots.width() / size.width(), dots.height() / size.height());
    resvg::render(&tree, scale, &mut pixmap.as_mut());
    pixmap.encode_png().map_err(words).map_err(Undrawn::Png)
}

/// Parsing options that know Figtree and nothing else, loaded once.
fn options() -> Options<'static> {
    static FONT_DB: OnceLock<Arc<Database>> = OnceLock::new();
    let fontdb = FONT_DB
        .get_or_init(|| {
            let mut fonts = Database::new();
            for font in FONTS {
                fonts.load_font_data(font.to_vec());
            }
            Arc::new(fonts)
        })
        .clone();
    Options {
        font_family: "Figtree".into(),
        fontdb,
        ..Options::default()
    }
}

#[cfg(test)]
mod tests {
    use super::Undrawn;
    use super::png;

    #[test]
    fn unreadable_label_outlines_return_an_error_instead_of_a_png() {
        let error = png("<svg").expect_err("invalid outlines");
        assert!(matches!(error, Undrawn::Outlines(_)), "{error}");
    }
}
