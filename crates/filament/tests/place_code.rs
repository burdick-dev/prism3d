//! Place codes, Classic 40 × 30 mm like a spool's label (Figma 140:2001): what they print, and
//! that every file type opens the place's page and keeps its size.

use filament::label::Format;
use filament::label::PlaceLabel;
use filament::label::Undrawn;
use filament::label::render_place;
use resvg::tiny_skia::Pixmap;

const RACK_PAGE: &str =
    "https://prism3d.example/filament/places/0f6c2f6e-0001-4000-8000-0000000000aa";

fn rack() -> PlaceLabel {
    PlaceLabel::new("shelf", "Rack C", RACK_PAGE.into())
}

/// Parsing options that know Figtree, so text left in a file is read as text, not dropped.
fn with_figtree() -> svg2pdf::usvg::Options<'static> {
    let mut fonts = svg2pdf::usvg::fontdb::Database::new();
    for font in [
        include_bytes!("../fonts/Figtree-Regular.ttf").as_slice(),
        include_bytes!("../fonts/Figtree-SemiBold.ttf").as_slice(),
        include_bytes!("../fonts/Figtree-Bold.ttf").as_slice(),
    ] {
        fonts.load_font_data(font.to_vec());
    }
    svg2pdf::usvg::Options {
        font_family: "Figtree".into(),
        fontdb: std::sync::Arc::new(fonts),
        ..svg2pdf::usvg::Options::default()
    }
}

/// Every text a template draws, in the order it draws them.
fn texts(group: &svg2pdf::usvg::Group) -> Vec<String> {
    group
        .children()
        .iter()
        .flat_map(|node| match node {
            svg2pdf::usvg::Node::Text(text) => text
                .chunks()
                .iter()
                .map(|chunk| chunk.text().to_string())
                .collect(),
            svg2pdf::usvg::Node::Group(inner) => texts(inner),
            svg2pdf::usvg::Node::Path(_) | svg2pdf::usvg::Node::Image(_) => Vec::new(),
        })
        .collect()
}

/// Whether a drawn file still holds text a reader would need the font for, rather than outlines.
fn holds_text(group: &svg2pdf::usvg::Group) -> bool {
    group.children().iter().any(|node| match node {
        svg2pdf::usvg::Node::Text(_) => true,
        svg2pdf::usvg::Node::Group(inner) => holds_text(inner),
        svg2pdf::usvg::Node::Path(_) | svg2pdf::usvg::Node::Image(_) => false,
    })
}

/// The text of the QR code in a PNG, read the way a phone would.
fn scan(png: &[u8]) -> String {
    let pixmap = Pixmap::decode_png(png).expect("png");
    let (width, height) = (pixmap.width() as usize, pixmap.height() as usize);
    let pixels = pixmap.data().to_vec();
    let mut image = rqrr::PreparedImage::prepare_from_greyscale(width, height, |x, y| {
        pixels[(y * width + x) * 4]
    });
    let grids = image.detect_grids();
    assert_eq!(grids.len(), 1, "one QR code");
    grids[0].decode().expect("decodes").1
}

/// The dark dots of a drawn PNG inside a box, left, top, right and bottom.
fn dark(png: &[u8], area: (u32, u32, u32, u32)) -> usize {
    let pixmap = Pixmap::decode_png(png).expect("png");
    let (left, top, right, bottom) = area;
    (top..bottom)
        .flat_map(|y| (left..right).map(move |x| (x, y)))
        .filter_map(|(x, y)| pixmap.pixel(x, y))
        .filter(|pixel| pixel.red() < 100)
        .count()
}

#[test]
fn a_place_code_names_its_kind_in_capitals_and_the_place_as_its_page_does() {
    assert_eq!(rack().kind, "SHELF");
    assert_eq!(rack().name, "Rack C");
    let dryer = PlaceLabel::new("dryer", "Sunlu dryer", RACK_PAGE.into());
    assert_eq!(dryer.kind, "DRYER");
    assert_eq!(
        PlaceLabel::new("ams", "H2D A", RACK_PAGE.into()).kind,
        "AMS"
    );
    assert_eq!(
        PlaceLabel::new("external", "U1 External 2", RACK_PAGE.into()).kind,
        "EXTERNAL HOLDER"
    );
    assert_eq!(
        PlaceLabel::new("used", "Used up", RACK_PAGE.into()).kind,
        "USED UP"
    );
}

#[test]
fn the_png_is_a_printer_dot_per_pixel_and_its_qr_code_opens_the_place() {
    let png = render_place(&rack(), Format::Png).expect("png");
    let pixmap = Pixmap::decode_png(&png).expect("decodes");
    assert_eq!((pixmap.width(), pixmap.height()), (320, 240));
    assert_eq!(scan(&png), RACK_PAGE);
    // Figma's layout: the kind and the name across the top, the help text bottom left, the QR
    // code bottom right, and nothing under the name's right-hand side.
    assert!(dark(&png, (16, 16, 80, 32)) > 40, "SHELF is drawn");
    assert!(dark(&png, (16, 40, 110, 72)) > 150, "Rack C is drawn");
    assert!(
        dark(&png, (16, 78, 140, 140)) > 150,
        "the help text is drawn"
    );
    assert_eq!(dark(&png, (140, 16, 304, 72)), 0, "the name ends short");
}

#[test]
fn a_long_name_ends_in_an_ellipsis_before_the_edge() {
    let name = "Garage storage rack beside the door › Top dry box";
    let long = PlaceLabel::new("shelf", name, RACK_PAGE.into());
    let svg = long.svg().expect("svg");
    let tree = svg2pdf::usvg::Tree::from_str(&svg, &with_figtree()).expect("parses");
    let drawn = texts(tree.root());
    let cut_short: Vec<&str> = drawn
        .iter()
        .filter_map(|text| text.strip_suffix('…'))
        .collect();
    let [kept] = cut_short.as_slice() else {
        panic!("one text cut short, not {drawn:?}");
    };
    // The start of the name is kept, at least its first two words, and the rest is left off.
    let left_off = name
        .strip_prefix(kept.trim_end())
        .expect("the name's start");
    assert!(kept.chars().count() >= 14, "{kept}");
    assert!(!left_off.is_empty(), "{kept}");
    let png = render_place(&long, Format::Png).expect("png");
    assert_eq!(
        dark(&png, (305, 0, 320, 240)),
        0,
        "nothing past the right margin"
    );
}

#[test]
fn every_file_type_holds_the_same_40_by_30_mm_code() {
    let svg = String::from_utf8(render_place(&rack(), Format::Svg).expect("svg")).expect("utf-8");
    let read = |text: &str| svg2pdf::usvg::Tree::from_str(text, &with_figtree()).expect("parses");
    assert!(!holds_text(read(&svg).root()), "text as outlines");
    let template = rack().svg().expect("svg");
    assert!(
        holds_text(read(&template).root()),
        "the template's text is text"
    );
    let pdf = render_place(&rack(), Format::Pdf).expect("pdf");
    let text = String::from_utf8_lossy(&pdf);
    let media = text
        .split("/MediaBox [")
        .nth(1)
        .and_then(|rest| rest.split(']').next())
        .expect("media box");
    let points: Vec<f64> = media
        .split_whitespace()
        .map(|n| n.parse().expect("number"))
        .collect();
    // 40 mm and 30 mm in points, 72 to the inch.
    assert!((points[2] - 113.39).abs() < 0.1, "{media}");
    assert!((points[3] - 85.04).abs() < 0.1, "{media}");
}

#[test]
fn a_link_too_long_for_a_sharp_qr_code_is_refused() {
    // Over 400 characters: a QR code of more than 72 squares across, too many for 144 dots.
    let long = format!("https://{}.example/filament", "prism3d".repeat(60));
    let label = PlaceLabel::new("shelf", "Rack C", long.clone());
    for format in [Format::Png, Format::Svg, Format::Pdf] {
        let refused = render_place(&label, format).expect_err("refused");
        assert_eq!(refused, Undrawn::LinkTooLong(long.clone()));
    }
}
