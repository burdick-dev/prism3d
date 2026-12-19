//! Reading a seller's invoice or order email, and reviewing what it would add (ADR 0026). The
//! files are invented, laid out as Bambu Lab's US store lays out its invoice PDF and its order
//! email; the PDF is built here from its text runs. The catalog is the test catalog, which knows
//! PLA Basic Red by Bambu Lab's code 10200 and no PETG-CF.

use chrono::NaiveDate;
use filament::catalog::Catalog;
use filament::invoice::FileKind;
use filament::invoice::Invoice;
use filament::invoice::Match;
use filament::invoice::Reading;
use filament::invoice::Refusal;
use filament::invoice::Vendor;
use filament::invoice::read;
use filament::invoice::review;
use filament::spool::BoughtAs;
use lopdf::Document;
use lopdf::Object;
use lopdf::Stream;
use lopdf::content::Content;
use lopdf::content::Operation;
use lopdf::dictionary;
use rust_decimal::Decimal;

const RED: &str = "0f6c2f6e-0001-4000-8000-000000000001";

const EMAIL: &[u8] = include_bytes!("fixtures/invoices/bambu-us-order.eml");

/// The text runs of an invoice PDF from Bambu Lab's US store, in the order its PDF draws them: the
/// items table, with runs wrapped as the real one wraps them, then the header, then the totals.
const PDF_RUNS: &[&str] = &[
    "Items",
    "Qty",
    "Price(excl.tax)",
    "Product",
    "discount",
    "Tax",
    "Tax",
    "amount",
    "Items",
    "SubTotal",
    "PLA Basic",
    "SKU: A00-R0-1.75-1000-",
    "SPLFREE",
    "Variant: Red (10200) / Refill /",
    "1kg",
    "3",
    "$14.99",
    "$5.00",
    "OHIO(6%)",
    "$2.40",
    "$39.97",
    "PETG-CF",
    "SKU: G50-D6-1.75-1000-",
    "SPLFREE",
    "Variant: Titan Gray (31101) /",
    "Refill / 1 kg",
    "2",
    "$31.99",
    "$22.39",
    "OHIO(6%)",
    "$2.50",
    "$41.59",
    "Hardened Steel Nozzle",
    "SKU: FAP014",
    "Variant: 0.4mm",
    "1",
    "$14.99",
    "OHIO(6%)",
    "$0.90",
    "$14.99",
    "Gift",
    "PETG Matte",
    "SKU: G03-W00-1.75-1000-SPL",
    "Variant: White(35100) / Filament",
    "with spool / 1kg",
    "1",
    "$16.99",
    "$16.99",
    "$0.00",
    "$0.00",
    "INVOICE",
    "INVOICE TO",
    "A. Maker",
    "maker@example.test",
    "1 Example Street, Springfield",
    "Bambu Lab US",
    "BAMBULAB USA INC",
    "8000 CENTRE PARK DRIVE,",
    "AUSTIN, TX 78754",
    "us.store.bambulab.com",
    "Invoice Number:",
    "BBLUS0000EXAMPLE",
    "Order Number:",
    "us000000000000000001",
    "Invoice Date: 2026-12-14",
    "Delivery Date:",
    "2026-12-14",
    "Thank you for your purchase!",
    "Items Subtotal",
    "$96.55",
    "Grand total",
    "$102.35",
];

/// A one-page PDF that draws each of `runs` as its own text run, as an invoice PDF does.
fn pdf_of(runs: &[&str]) -> Vec<u8> {
    let mut document = Document::with_version("1.7");
    let pages = document.new_object_id();
    let font = document.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica",
        "Encoding" => "WinAnsiEncoding",
    });
    let resources = document.add_object(dictionary! { "Font" => dictionary! { "F1" => font } });
    let mut operations = Vec::new();
    for (at, run) in runs.iter().enumerate() {
        let y = 820 - 10 * i64::try_from(at).expect("few runs");
        operations.extend([
            Operation::new("BT", vec![]),
            Operation::new("Tf", vec!["F1".into(), 8.into()]),
            Operation::new("Td", vec![40.into(), y.into()]),
            Operation::new("Tj", vec![win_ansi(run)]),
            Operation::new("ET", vec![]),
        ]);
    }
    let content = Content { operations }.encode().expect("content");
    let contents = document.add_object(Stream::new(dictionary! {}, content));
    let page = document.add_object(dictionary! {
        "Type" => "Page", "Parent" => pages, "Contents" => contents, "Resources" => resources,
        "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
    });
    document.objects.insert(
        pages,
        Object::Dictionary(
            dictionary! { "Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1 },
        ),
    );
    let root = document.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
    document.trailer.set("Root", root);
    let mut file = Vec::new();
    document.save_to(&mut file).expect("saved");
    file
}

/// `run` as a PDF string in the font's WinAnsi encoding, where the euro sign is byte 0x80.
fn win_ansi(run: &str) -> Object {
    let bytes = run
        .chars()
        .map(|c| {
            if c == '€' {
                0x80
            } else {
                u8::try_from(c).expect("Latin-1")
            }
        })
        .collect();
    Object::String(bytes, lopdf::StringFormat::Literal)
}

fn catalog() -> Catalog {
    Catalog::open(test_support::catalog())
        .expect("readable")
        .expect("a catalog")
}

fn invoice(file: &[u8]) -> Invoice {
    match read(file).expect("read") {
        Reading::Read(invoice) => invoice,
        Reading::NoParser(kind) => panic!("no parser read the {kind:?}"),
    }
}

fn money(text: &str) -> Decimal {
    text.parse().expect("money")
}

#[test]
fn a_bambu_lab_invoice_pdf_reads_every_line_with_its_total_after_discount() {
    let invoice = invoice(&pdf_of(PDF_RUNS));
    assert_eq!(invoice.vendor, Vendor::BambuLab);
    assert_eq!(
        invoice.order_number.as_deref(),
        Some("us000000000000000001")
    );
    assert_eq!(invoice.order_date, None, "the PDF gives no order date");
    assert_eq!(invoice.invoice_date, NaiveDate::from_ymd_opt(2026, 12, 14));
    assert_eq!(invoice.currency.as_deref(), Some("USD"));
    let read: Vec<_> = invoice
        .lines
        .iter()
        .map(|line| (line.name.as_str(), line.quantity, line.total, line.gift))
        .collect();
    assert_eq!(
        read,
        [
            ("PLA Basic", 3, money("39.97"), false),
            ("PETG-CF", 2, money("41.59"), false),
            ("Hardened Steel Nozzle", 1, money("14.99"), false),
            ("PETG Matte", 1, money("0.00"), true),
        ]
    );
    let first = &invoice.lines[0];
    assert_eq!(first.sku.as_deref(), Some("A00-R0-1.75-1000-SPLFREE"));
    assert_eq!(first.detail.as_deref(), Some("Red (10200) / Refill / 1kg"));
    let titan = invoice.lines[1].filament.as_ref().expect("filament");
    assert_eq!(
        (
            titan.product.as_str(),
            titan.color.as_str(),
            titan.code.as_deref()
        ),
        ("PETG-CF", "Titan Gray", Some("31101"))
    );
    assert_eq!(titan.bought_as, BoughtAs::Refill);
    assert_eq!(titan.net_grams, money("1000"));
    assert!(
        invoice.lines[2].filament.is_none(),
        "a nozzle is not filament"
    );
    let gift = invoice.lines[3].filament.as_ref().expect("filament");
    assert_eq!(
        (gift.color.as_str(), gift.bought_as),
        ("White", BoughtAs::Spool)
    );
}

#[test]
fn a_bambu_lab_order_email_reads_the_same_lines_and_the_day_it_was_sent() {
    let invoice = invoice(EMAIL);
    assert_eq!(invoice.vendor, Vendor::BambuLab);
    assert_eq!(
        invoice.order_number.as_deref(),
        Some("us000000000000000001")
    );
    assert_eq!(invoice.order_date, NaiveDate::from_ymd_opt(2026, 12, 13));
    assert_eq!(invoice.currency.as_deref(), Some("USD"));
    let read: Vec<_> = invoice
        .lines
        .iter()
        .map(|line| {
            let filament = line.filament.as_ref();
            (
                line.name.as_str(),
                line.quantity,
                line.total,
                line.gift,
                filament.and_then(|filament| filament.code.as_deref()),
            )
        })
        .collect();
    assert_eq!(
        read,
        [
            ("PLA Basic", 3, money("39.97"), false, Some("10200")),
            ("PETG-CF", 2, money("41.59"), false, Some("31101")),
            ("Hardened Steel Nozzle", 1, money("14.99"), false, None),
            ("PETG Matte", 1, money("0.00"), true, Some("35100")),
        ]
    );
}

#[test]
fn the_review_matches_by_code_prices_each_spool_and_leaves_out_what_is_not_filament() {
    let review = review(&invoice(&pdf_of(PDF_RUNS)), &catalog()).expect("review");
    assert_eq!(review.order.seller, "Bambu Lab");
    assert_eq!(
        review.order.bought_on,
        NaiveDate::from_ymd_opt(2026, 12, 14)
    );
    let [red, titan, nozzle, gift] = review.lines.as_slice() else {
        panic!("four lines: {:?}", review.lines);
    };
    match &red.found {
        Match::Matched { color } => assert_eq!(color.id, RED),
        other => panic!("PLA Basic Red matches by 10200: {other:?}"),
    }
    assert_eq!((red.spools, red.price_each), (3, money("13.32")));
    assert!(matches!(&titan.found, Match::Unmatched { candidates } if candidates.is_empty()));
    assert_eq!(
        (titan.spools, titan.price_each),
        (2, money("20.80")),
        "$41.59 for two is $20.795 each, and half a cent rounds up"
    );
    assert_eq!((&nozzle.found, nozzle.spools), (&Match::NotFilament, 0));
    assert_eq!((gift.spools, gift.price_each), (1, Decimal::ZERO));
    assert_eq!(review.spools, 6);
    assert_eq!(review.total, money("81.56"), "the nozzle is left out");
}

#[test]
fn files_no_parser_reads_say_what_they_are_and_other_files_are_refused() {
    let other_pdf = pdf_of(&["Receipt", "Thank you"]);
    assert_eq!(read(&other_pdf), Ok(Reading::NoParser(FileKind::Pdf)));
    let png = b"\x89PNG\r\n\x1a\n rest of a photo";
    assert_eq!(read(png), Ok(Reading::NoParser(FileKind::Image)));
    let other_email = b"From: Shop <orders@shop.example>\r\nSubject: Your order\r\n\r\nThanks";
    assert_eq!(read(other_email), Ok(Reading::NoParser(FileKind::Email)));
    assert_eq!(read(b"name,color\nPLA,Red\n"), Err(Refusal::NotSupported));
    assert_eq!(read(b"%PDF-1.7 not really"), Err(Refusal::Unreadable));
    let large = vec![b'%'; filament::invoice::MAX_FILE + 1];
    assert_eq!(read(&large), Err(Refusal::TooLarge));
}

#[test]
fn an_email_with_a_bambu_lab_invoice_attached_reads_the_attachment() {
    use std::fmt::Write;
    let attached = pdf_of(PDF_RUNS);
    let mut encoded = String::new();
    for chunk in attached.chunks(57) {
        writeln!(encoded, "{}", base64(chunk)).expect("written");
    }
    let email = format!(
        "From: Me <me@example.test>\r\nSubject: Fwd: invoice\r\nMIME-Version: 1.0\r\n\
         Content-Type: multipart/mixed; boundary=\"b\"\r\n\r\n--b\r\nContent-Type: text/plain\r\n\r\n\
         See attached.\r\n--b\r\nContent-Type: application/pdf; name=\"invoice.pdf\"\r\n\
         Content-Disposition: attachment; filename=\"invoice.pdf\"\r\n\
         Content-Transfer-Encoding: base64\r\n\r\n{encoded}--b--\r\n"
    );
    let invoice = invoice(email.as_bytes());
    assert_eq!(
        invoice.order_number.as_deref(),
        Some("us000000000000000001")
    );
    assert_eq!(invoice.lines.len(), 4);
}

fn base64(bytes: &[u8]) -> String {
    const TABLE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for (at, shift) in [18, 12, 6, 0].into_iter().enumerate() {
            if at <= chunk.len() {
                out.push(char::from(TABLE[((n >> shift) & 63) as usize]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

#[test]
fn another_bambu_lab_store_names_its_currency_by_its_symbol_or_not_at_all() {
    let euro = pdf_of(&[
        "PLA Basic",
        "SKU: A00-R0-1.75-1000-SPL",
        "Variant: Red (10200) / Filament with spool / 1kg",
        "1",
        "€19.99",
        "€19.99",
        "Bambulab GmbH",
        "eu.store.bambulab.com",
    ]);
    assert_eq!(invoice(&euro).currency.as_deref(), Some("EUR"));
    let unknown = pdf_of(&[
        "PLA Basic",
        "SKU: A00-R0-1.75-1000-SPL",
        "Variant: Red (10200) / Filament with spool / 1kg",
        "1",
        "$19.99",
        "$19.99",
        "Bambulab Limited",
        "store.bambulab.com",
    ]);
    let invoice = invoice(&unknown);
    assert_eq!((invoice.currency, invoice.order_number), (None, None));
}

#[test]
fn a_pdf_with_more_pages_than_any_invoice_is_refused() {
    let mut document = Document::load_mem(&pdf_of(&["Receipt"])).expect("pdf");
    let root = document
        .trailer
        .get(b"Root")
        .and_then(Object::as_reference)
        .expect("root");
    let pages = document
        .get_object(root)
        .and_then(Object::as_dict)
        .and_then(|catalog| catalog.get(b"Pages"))
        .and_then(Object::as_reference)
        .expect("pages");
    let first = *document.get_pages().values().next().expect("a page");
    let page = document
        .get_object(first)
        .and_then(Object::as_dict)
        .expect("page")
        .clone();
    let kids: Vec<Object> = (0..201)
        .map(|_| document.add_object(page.clone()).into())
        .collect();
    let tree = document
        .get_object_mut(pages)
        .and_then(Object::as_dict_mut)
        .expect("tree");
    tree.set("Kids", kids);
    tree.set("Count", 201);
    let mut file = Vec::new();
    document.save_to(&mut file).expect("saved");
    assert_eq!(read(&file), Err(Refusal::Unreadable));
}
