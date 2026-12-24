//! Catalog and library labels, Classic 40 × 30 mm (ADR 0017): what they print, and that every
//! file type scans and keeps its size.

use filament::catalog::Catalog;
use filament::details::Details;
use filament::details::SizeDetails;
use filament::label::Choices;
use filament::label::Format;
use filament::label::Label;
use filament::label::Rgb;
use filament::label::Slot;
use filament::label::Undrawn;
use filament::label::render;
use filament::label::svg;
use resvg::tiny_skia::Pixmap;
use resvg::tiny_skia::Transform;

/// Bambu Lab PLA Basic in Red, #C12E1F, TD 1.6.
const RED: &str = "0f6c2f6e-0001-4000-8000-000000000001";
const RED_PAGE: &str =
    "https://prism3d.example/filament/catalog/colors/0f6c2f6e-0001-4000-8000-000000000001";

fn catalog() -> Catalog {
    Catalog::open(test_support::catalog())
        .expect("readable")
        .expect("a catalog")
}

fn red_label(choices: Choices) -> Label {
    let catalog = catalog();
    let (filament, color) = catalog.color(RED).expect("query").expect("red");
    Label::for_color(&filament, &color, choices, RED_PAGE.into())
}

fn slot(name: &str, value: &str) -> (String, String) {
    (name.into(), value.into())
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

/// Whether a drawn file still holds text a reader would need the font for, rather than outlines.
fn holds_text(group: &svg2pdf::usvg::Group) -> bool {
    group.children().iter().any(|node| match node {
        svg2pdf::usvg::Node::Text(_) => true,
        svg2pdf::usvg::Node::Group(inner) => holds_text(inner),
        svg2pdf::usvg::Node::Path(_) | svg2pdf::usvg::Node::Image(_) => false,
    })
}

/// The text of the QR code in a PNG label, read the way a phone would.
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

#[test]
fn a_catalog_label_prints_the_color_with_figmas_default_slots() {
    let label = red_label(Choices::COLOR);
    assert_eq!(label.brand, "BAMBU LAB");
    assert_eq!(label.code, None);
    assert_eq!(label.material, "PLA · PLA Basic");
    assert_eq!(label.color, "Red");
    assert_eq!(label.rgb.as_deref(), Some("#C12E1F"));
    assert_eq!(
        label.slots,
        [
            slot("Nozzle", "190–230 °C"),
            slot("Bed", "35–45 °C"),
            slot("Dry", "55 °C · 8 h"),
            slot("TD", "1.6"),
        ]
    );
}

#[test]
fn a_library_label_prints_the_spool_code_and_its_home() {
    let catalog = catalog();
    let (filament, color) = catalog.color(RED).expect("query").expect("red");
    let copy = Details::copy(&filament, &color, SizeDetails::default(), Some("1"));
    let found = Some(&copy);
    let link = "https://prism3d.example/filament/s/K7Q2M".to_string();
    // By default the last slot is the chamber.
    let default = Label::for_spool(
        "K7Q2M",
        found,
        Some("Cube shelf"),
        Choices::SPOOL,
        link.clone(),
    );
    assert_eq!(default.slots[3], slot("Chamber", "15–35 °C"));
    let homed = Choices {
        slots: [Slot::Nozzle, Slot::Bed, Slot::Dry, Slot::Home],
        ..Choices::SPOOL
    };
    let home = Label::for_spool("K7Q2M", found, Some("Cube shelf"), homed, link.clone());
    assert_eq!(home.code.as_deref(), Some("K7Q2M"));
    assert_eq!(home.slots[3], slot("Home", "Cube shelf"));
    let homeless = Label::for_spool("K7Q2M", found, None, homed, link);
    assert_eq!(homeless.slots[3], slot("Home", "—"), "a spool with no home");
    assert_eq!(
        Choices::SPOOL.slots,
        [Slot::Nozzle, Slot::Bed, Slot::Dry, Slot::Chamber]
    );
    assert_eq!(Slot::parse("home"), Some(Slot::Home));
    assert_eq!(
        Slot::parse("net"),
        None,
        "labels print only what stays true"
    );
    assert_eq!(Slot::parse("place"), None);
    assert!(Slot::Home.spools_own() && !Slot::Td.spools_own());

    // A catalog label has no spool, so no home.
    let catalog_label = red_label(Choices {
        slots: [Slot::Home, Slot::Td, Slot::Empty, Slot::Empty],
        ..Choices::COLOR
    });
    assert_eq!(catalog_label.slots[0], slot("Home", "—"));
}

#[test]
fn a_linked_spools_label_reads_its_copy_as_the_catalog_label_reads_the_catalog() {
    let catalog = catalog();
    let (filament, color) = catalog.color(RED).expect("query").expect("red");
    let copy = Details::copy(&filament, &color, SizeDetails::default(), Some("1"));
    let choices = Choices::COLOR;
    let spool = Label::for_spool("K7Q2M", Some(&copy), None, choices, RED_PAGE.into());
    let color_label = red_label(choices);
    assert_eq!(
        (
            spool.brand,
            spool.material,
            spool.color,
            spool.rgb,
            spool.slots
        ),
        (
            color_label.brand,
            color_label.material,
            color_label.color,
            color_label.rgb,
            color_label.slots
        )
    );
}

#[test]
fn a_spools_label_prints_the_values_edited_on_it() {
    let catalog = catalog();
    let (filament, color) = catalog.color(RED).expect("query").expect("red");
    let copy = Details::copy(&filament, &color, SizeDetails::default(), Some("1"));
    let edits =
        serde_json::json!({ "color.name": "Brick", "filament.bed": { "min": 50.0, "max": 60.0 } });
    let edits = serde_json::from_value(edits).expect("edits");
    let edited = copy.effective(&edits).expect("fits").details;
    let label = Label::for_spool(
        "K7Q2M",
        Some(&edited),
        None,
        Choices::SPOOL,
        RED_PAGE.into(),
    );
    assert_eq!(label.color, "Brick");
    assert_eq!(label.slots[1], slot("Bed", "50–60 °C"));
}

#[test]
fn each_slot_shows_what_was_picked_and_a_dash_for_what_no_catalog_has() {
    let choices = Choices {
        rgb: Rgb::Numbers,
        slots: [Slot::Density, Slot::Chamber, Slot::MaxFlow, Slot::Empty],
    };
    let label = red_label(choices);
    assert_eq!(label.rgb.as_deref(), Some("193, 46, 31"));
    assert_eq!(
        label.slots,
        [
            slot("Density", "1.26 g/cm³"),
            slot("Chamber", "15–35 °C"),
            slot("Max flow", "—"),
            slot("", ""),
        ]
    );
    let plain = red_label(Choices {
        rgb: Rgb::None,
        ..Choices::COLOR
    });
    assert_eq!(plain.rgb, None);
}

#[test]
fn a_spool_without_a_catalog_color_still_gets_its_code_and_dashes() {
    let label = Label::for_spool(
        "B3XR9",
        None,
        None,
        Choices::SPOOL,
        "https://p.example/filament/s/B3XR9".into(),
    );
    assert_eq!(label.color, "No catalog color");
    assert_eq!(label.rgb, None);
    assert_eq!(label.slots[0], slot("Nozzle", "—"));
    assert_eq!(label.slots[3], slot("Chamber", "—"));
}

#[test]
fn the_png_has_one_pixel_per_printer_dot_and_its_qr_code_opens_the_colors_page() {
    let png = render(&red_label(Choices::COLOR), Format::Png).expect("png");
    let pixmap = Pixmap::decode_png(&png).expect("decodes");
    assert_eq!((pixmap.width(), pixmap.height()), (320, 240));
    assert_eq!(scan(&png), RED_PAGE);
}

#[test]
fn a_link_too_long_for_a_sharp_qr_code_is_refused_rather_than_printed_without_one() {
    let catalog = catalog();
    let (filament, color) = catalog.color(RED).expect("query").expect("red");
    let long = format!("https://{}.example/filament", "prism3d".repeat(20));
    let label = Label::for_color(&filament, &color, Choices::COLOR, long);
    for format in [Format::Png, Format::Svg, Format::Pdf] {
        let refused = render(&label, format).expect_err("refused");
        assert_eq!(refused, Undrawn::LinkTooLong(label.link.clone()));
    }
}

#[test]
fn a_link_holding_more_than_any_qr_code_can_is_refused_as_too_long() {
    let catalog = catalog();
    let (filament, color) = catalog.color(RED).expect("query").expect("red");
    let endless = format!("https://prism3d.example/filament/{}", "spool".repeat(800));
    let label = Label::for_color(&filament, &color, Choices::COLOR, endless);
    let refused = render(&label, Format::Svg).expect_err("refused");
    assert_eq!(refused, Undrawn::LinkTooLong(label.link.clone()));
}

#[test]
fn the_qr_codes_squares_start_and_end_on_whole_dots() {
    let template = svg(&red_label(Choices::COLOR)).expect("svg");
    let path = template
        .split("<path d=\"")
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .expect("QR path");
    let numbers: Vec<&str> = path
        .split(|c: char| c.is_ascii_alphabetic() || c == ' ')
        .filter(|part| !part.is_empty())
        .collect();
    assert!(!numbers.is_empty());
    for number in numbers {
        assert!(
            number.trim_start_matches('-').parse::<u32>().is_ok(),
            "{number} is a whole dot"
        );
    }
}

#[test]
fn the_svg_carries_its_text_as_outlines_so_it_prints_without_the_font() {
    let label = red_label(Choices::COLOR);
    let file = String::from_utf8(render(&label, Format::Svg).expect("svg")).expect("utf-8");

    // Drawn with no fonts at all, the brand and the color name are still there, where Figma
    // puts them: the brand along the top and the name under the black bar.
    let options = resvg::usvg::Options::default();
    let resolvers = resvg::usvg::Resolvers::default();
    let tree = resvg::usvg::Tree::from_data(file.as_bytes(), &options, &resolvers).expect("parses");
    let read = |text: &str| svg2pdf::usvg::Tree::from_str(text, &with_figtree()).expect("parses");
    assert!(
        !holds_text(read(&file).root()),
        "no text left to need Figtree"
    );
    let template = svg(&label).expect("svg");
    assert!(
        holds_text(read(&template).root()),
        "the template's text is text"
    );
    let mut pixmap = Pixmap::new(320, 240).expect("pixmap");
    let size = tree.size();
    let scale = Transform::from_scale(320.0 / size.width(), 240.0 / size.height());
    resvg::render(&tree, scale, &mut pixmap.as_mut());
    let png = render(&label, Format::Png).expect("png");
    assert!(
        Pixmap::decode_png(&png).expect("decodes").data() == pixmap.data(),
        "SVG and PNG draw the same label"
    );
    let dark = |left: u32, top: u32, right: u32, bottom: u32| {
        (top..bottom)
            .flat_map(|y| (left..right).map(move |x| (x, y)))
            .filter_map(|(x, y)| pixmap.pixel(x, y))
            .filter(|pixel| pixel.alpha() > 128 && pixel.red() < 100)
            .count()
    };
    assert!(dark(12, 10, 130, 34) > 150, "BAMBU LAB is drawn");
    assert!(dark(12, 68, 60, 96) > 80, "Red is drawn");
    assert_eq!(
        dark(100, 68, 200, 96),
        0,
        "nothing between the name and the hex"
    );
}

#[test]
fn the_pdf_is_one_page_of_40_by_30_mm() {
    let pdf = render(&red_label(Choices::COLOR), Format::Pdf).expect("pdf");
    assert!(pdf.starts_with(b"%PDF"));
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

/// Each `<text>` the template draws: its x and what it says.
fn texts(template: &str) -> Vec<(f64, String)> {
    template
        .split("<text x=\"")
        .skip(1)
        .map(|rest| {
            let x = rest.split('"').next().expect("x").parse().expect("number");
            let content = rest.split('>').nth(1).and_then(|c| c.split('<').next());
            (x, content.expect("text").to_string())
        })
        .collect()
}

/// The x where the slot value `value` is drawn.
fn value_x(template: &str, value: &str) -> f64 {
    texts(template)
        .into_iter()
        .find(|(_, content)| content == value)
        .map(|(x, _)| x)
        .expect("value drawn")
}

#[test]
fn every_slot_name_prints_whole_and_its_value_follows_the_widest() {
    let with = |slots| {
        svg(&red_label(Choices {
            slots,
            ..Choices::COLOR
        }))
        .expect("svg")
    };
    let chamber = with([Slot::Nozzle, Slot::Bed, Slot::Dry, Slot::Chamber]);
    let drawn = texts(&chamber);
    assert!(
        drawn.iter().any(|(_, content)| content == "Chamber"),
        "{drawn:?}"
    );
    // No name is cut short: nothing drawn ends in an ellipsis.
    let cut_short: Vec<&str> = drawn
        .iter()
        .filter_map(|(_, content)| content.strip_suffix('…'))
        .collect();
    assert_eq!(cut_short, Vec::<&str>::new());

    // Values start right after the widest name, not in a fixed column.
    let short = with([Slot::Td, Slot::Bed, Slot::Dry, Slot::Empty]);
    let (narrow, wide) = (value_x(&short, "35–45 °C"), value_x(&chamber, "35–45 °C"));
    assert!(narrow < wide, "{narrow} < {wide}");
    // Bed is the widest of TD, Bed and Dry, so their values sit just past it.
    let bed = with([Slot::Bed, Slot::Empty, Slot::Empty, Slot::Empty]);
    assert_eq!(value_x(&bed, "35–45 °C"), narrow);

    let names = [
        (Slot::Chamber, "Chamber"),
        (Slot::MaxFlow, "Max flow"),
        (Slot::Density, "Density"),
        (Slot::Home, "Home"),
        (Slot::Nozzle, "Nozzle"),
        (Slot::Fan, "Fan"),
        (Slot::Td, "TD"),
        (Slot::Dry, "Dry"),
    ];
    for four in names.chunks(4) {
        let drawn = texts(&with([four[0].0, four[1].0, four[2].0, four[3].0]));
        for (_, name) in four {
            assert!(
                drawn.iter().any(|(_, content)| content == name),
                "{name} prints whole: {drawn:?}"
            );
        }
    }
}
