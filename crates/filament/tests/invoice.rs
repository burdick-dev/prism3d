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

/// A one-page PDF that draws each of `runs` as its own text object, as an invoice PDF does.
fn pdf_of(runs: &[&str]) -> Vec<u8> {
    pdf_of_pages(&[runs])
}

/// A PDF whose pages draw `pages`' runs in the standard Helvetica font, in WinAnsi, as invoice
/// generators write them: written out by hand, objects and cross-reference table.
fn pdf_of_pages(pages: &[&[&str]]) -> Vec<u8> {
    let mut objects: Vec<Vec<u8>> = Vec::new();
    let kids: Vec<String> = (0..pages.len())
        .map(|page| format!("{} 0 R", 4 + 2 * page))
        .collect();
    objects.push(b"<< /Type /Catalog /Pages 2 0 R >>".to_vec());
    objects.push(
        format!(
            "<< /Type /Pages /Kids [{}] /Count {} >>",
            kids.join(" "),
            pages.len()
        )
        .into_bytes(),
    );
    objects.push(
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>"
            .to_vec(),
    );
    for (page, runs) in pages.iter().enumerate() {
        let mut content = Vec::new();
        for (at, run) in runs.iter().enumerate() {
            let y = 820 - 10 * at;
            content.extend(format!("BT /F1 8 Tf 40 {y} Td (").into_bytes());
            content.extend(win_ansi(run));
            content.extend(b") Tj ET\n");
        }
        objects.push(
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] \
                 /Resources << /Font << /F1 3 0 R >> >> /Contents {} 0 R >>",
                5 + 2 * page
            )
            .into_bytes(),
        );
        let mut stream = format!("<< /Length {} >>\nstream\n", content.len()).into_bytes();
        stream.extend(content);
        stream.extend(b"\nendstream");
        objects.push(stream);
    }
    pdf_file(&objects)
}

/// `objects` as a PDF file, numbered from 1, the first being the catalog.
fn pdf_file(objects: &[Vec<u8>]) -> Vec<u8> {
    let mut file = b"%PDF-1.7\n".to_vec();
    let mut offsets = Vec::new();
    for (at, object) in objects.iter().enumerate() {
        offsets.push(file.len());
        file.extend(format!("{} 0 obj\n", at + 1).into_bytes());
        file.extend(object);
        file.extend(b"\nendobj\n");
    }
    let xref = file.len();
    file.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).into_bytes());
    for offset in offsets {
        file.extend(format!("{offset:010} 00000 n \n").into_bytes());
    }
    file.extend(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            objects.len() + 1
        )
        .into_bytes(),
    );
    file
}

/// The PDF `pdf_of` makes, drawn as invoices really draw text: even runs in an embedded CID font
/// whose codes mean nothing without its ToUnicode map, each run split by a kerning adjustment;
/// odd runs in a simple font whose map covers only the capitals, moved to 0x81–0x9A, so every
/// other character falls back to WinAnsi. A blank page with no contents follows.
fn pdf_in_embedded_fonts(runs: &[&str]) -> Vec<u8> {
    let mut cids: Vec<char> = Vec::new();
    let mut content = Vec::new();
    for (at, run) in runs.iter().enumerate() {
        let y = 820 - 10 * at;
        if at % 2 == 0 {
            let codes: Vec<String> = run.chars().map(|c| cid_of(c, &mut cids)).collect();
            let (first, second) = codes.split_at(codes.len() / 2);
            content.extend(
                format!(
                    "BT /F1 8 Tf 40 {y} Td [<{}> -120 <{}>] TJ ET\n",
                    first.concat(),
                    second.concat()
                )
                .into_bytes(),
            );
        } else {
            let moved: Vec<u8> = win_ansi(run).into_iter().map(capital_moved).collect();
            content.extend(format!("BT /F2 8 Tf 40 {y} Td (").into_bytes());
            content.extend(moved);
            content.extend(b") Tj ET\n");
        }
    }
    let cid_map: Vec<String> = cids
        .iter()
        .enumerate()
        .map(|(at, &c)| format!("<{:04X}> <{:04X}>", at + 1, u32::from(c)))
        .collect();
    let capitals: Vec<String> = (b'A'..=b'Z')
        .map(|capital| format!("<{:02X}> <{:04X}>", capital + 0x40, capital))
        .collect();
    let descriptor = "/FontDescriptor 9 0 R";
    let objects = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [3 0 R 10 0 R] /Count 2 >>".to_vec(),
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] \
           /Resources << /Font << /F1 5 0 R /F2 7 0 R >> >> /Contents 4 0 R >>"
            .to_vec(),
        stream(&content),
        b"<< /Type /Font /Subtype /Type0 /BaseFont /Invented /Encoding /Identity-H \
           /DescendantFonts [6 0 R] /ToUnicode 8 0 R >>"
            .to_vec(),
        format!(
            "<< /Type /Font /Subtype /CIDFontType2 /BaseFont /Invented /CIDSystemInfo \
             << /Registry (Adobe) /Ordering (Identity) /Supplement 0 >> {descriptor} /DW 500 >>"
        )
        .into_bytes(),
        format!(
            "<< /Type /Font /Subtype /TrueType /BaseFont /Invented {descriptor} \
             /ToUnicode 11 0 R >>"
        )
        .into_bytes(),
        stream(&to_unicode("<0000> <FFFF>", &cid_map)),
        b"<< /Type /FontDescriptor /FontName /Invented /Flags 32 /FontBBox [0 0 500 700] \
           /ItalicAngle 0 /Ascent 700 /Descent 0 /CapHeight 700 /StemV 80 >>"
            .to_vec(),
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] >>".to_vec(),
        stream(&to_unicode("<00> <FF>", &capitals)),
    ];
    pdf_file(&objects)
}

/// `c`'s code in the embedded CID font, as hex: its place among the characters seen so far.
fn cid_of(c: char, cids: &mut Vec<char>) -> String {
    let cid = cids
        .iter()
        .position(|&known| known == c)
        .unwrap_or_else(|| {
            cids.push(c);
            cids.len() - 1
        });
    format!("{:04X}", cid + 1)
}

/// `byte` in the embedded simple font, which draws capitals from 0x81.
fn capital_moved(byte: u8) -> u8 {
    if byte.is_ascii_uppercase() {
        byte + 0x40
    } else {
        byte
    }
}

/// A ToUnicode CMap over `codes` mapping each pair in `pairs`, a hundred to a block.
fn to_unicode(codes: &str, pairs: &[String]) -> Vec<u8> {
    let mut map = format!(
        "/CIDInit /ProcSet findresource begin 12 dict begin begincmap\n\
         /CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n\
         /CMapName /Invented-UCS def /CMapType 2 def\n\
         1 begincodespacerange {codes} endcodespacerange\n"
    );
    for block in pairs.chunks(100) {
        map.push_str(&format!(
            "{} beginbfchar\n{}\nendbfchar\n",
            block.len(),
            block.join("\n")
        ));
    }
    map.push_str("endcmap CMapName currentdict /CMap defineresource pop end end");
    map.into_bytes()
}

fn stream(content: &[u8]) -> Vec<u8> {
    let mut stream = format!("<< /Length {} >>\nstream\n", content.len()).into_bytes();
    stream.extend(content);
    stream.extend(b"\nendstream");
    stream
}

/// `run` as a PDF string's bytes in WinAnsi, where the euro sign is 0x80, with the characters a
/// literal string escapes escaped.
fn win_ansi(run: &str) -> Vec<u8> {
    let mut bytes = Vec::new();
    for c in run.chars() {
        match c {
            '€' => bytes.push(0x80),
            '(' | ')' | '\\' => bytes.extend([b'\\', u8::try_from(c).expect("ASCII")]),
            _ => bytes.push(u8::try_from(c).expect("Latin-1")),
        }
    }
    bytes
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
    assert_eq!(invoice.vendor, Some(Vendor::BambuLab));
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
            titan.color.as_deref(),
            titan.code.as_deref()
        ),
        ("PETG-CF", Some("Titan Gray"), Some("31101"))
    );
    assert_eq!(titan.bought_as, BoughtAs::Refill);
    assert_eq!(titan.net_grams, Some(money("1000")));
    assert!(
        invoice.lines[2].filament.is_none(),
        "a nozzle is not filament"
    );
    let gift = invoice.lines[3].filament.as_ref().expect("filament");
    assert_eq!(
        (gift.color.as_deref(), gift.bought_as),
        (Some("White"), BoughtAs::Spool)
    );
}

#[test]
fn a_bambu_lab_order_email_reads_the_same_lines_and_the_day_it_was_sent() {
    let invoice = invoice(EMAIL);
    assert_eq!(invoice.vendor, Some(Vendor::BambuLab));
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
    assert_eq!(
        (red.spools, red.price_each),
        (Some(3), Some(money("13.32")))
    );
    assert!(matches!(&titan.found, Match::Unmatched { candidates } if candidates.is_empty()));
    assert_eq!(
        (titan.spools, titan.price_each),
        (Some(2), Some(money("20.80"))),
        "$41.59 for two is $20.795 each, and half a cent rounds up"
    );
    assert_eq!(
        (&nozzle.found, nozzle.spools),
        (&Match::NotFilament, Some(0))
    );
    assert_eq!(
        (gift.spools, gift.price_each),
        (Some(1), Some(Decimal::ZERO))
    );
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
         See attached.\r\n--b\r\nContent-Type: application/octet-stream; name=\"invoice.pdf\"\r\n\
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
    let page: &[&str] = &["Receipt"];
    assert_eq!(
        read(&pdf_of_pages(&[page; 200])),
        Ok(Reading::NoParser(FileKind::Pdf))
    );
    assert_eq!(read(&pdf_of_pages(&[page; 201])), Err(Refusal::Unreadable));
}

#[test]
fn a_line_buying_more_than_anyone_reviews_is_not_read() {
    let runs = |quantity: &'static str| -> Vec<&'static str> {
        vec![
            "PLA Basic",
            "SKU: A00-R0-1.75-1000-SPL",
            "Variant: Red (10200) / Refill / 1kg",
            quantity,
            "$14.99",
            "$14.99",
            "us.store.bambulab.com",
        ]
    };
    assert_eq!(invoice(&pdf_of(&runs("9999"))).lines[0].quantity, 9_999);
    assert_eq!(
        read(&pdf_of(&runs("10000"))),
        Ok(Reading::NoParser(FileKind::Pdf))
    );
    assert_eq!(
        read(&pdf_of(&runs("0"))),
        Ok(Reading::NoParser(FileKind::Pdf))
    );
}

#[test]
fn a_pdf_drawn_in_embedded_fonts_reads_through_their_unicode_maps() {
    assert_eq!(
        read(&pdf_in_embedded_fonts(PDF_RUNS)),
        read(&pdf_of(PDF_RUNS)),
    );
}

const PRUSA_ORANGE: &str = "0f6c2f6e-0001-4000-8000-000000000005";

/// The text runs of a receipt Global-e makes for a Prusa order to the US, invented, in the order
/// its PDF draws them. One description wraps onto a second run.
const GLOBAL_E_RUNS: &[&str] = &[
    "Receipt",
    "Billing address",
    "Delivery address",
    "Sold By",
    "Ada Example",
    "1 Example Street",
    "Springfield, Illinois, 62701",
    "US",
    "Global-e NL B.V",
    "Example Street 1",
    "Amsterdam, 1000 AA",
    "Netherlands",
    "Order Information",
    "Order #",
    "GE10000000001NL",
    "Order date",
    "2 March 2026",
    "Ordered Items",
    "Description",
    "Qty",
    "Unit price",
    "Item subtotal",
    "Prusament PETG Color Bundle 3+1 FREE",
    "1",
    "$ 99.99",
    "$ 99.99",
    "Prusament PETG Prusa Orange",
    "1kg",
    "2",
    "$ 24.99",
    "$ 49.98",
    "Prusament PLA Starter Bundle",
    "1",
    "$ 59.99",
    "$ 59.99",
    "Nozzle 0.4mm",
    "1",
    "$ 9.99",
    "$ 9.99",
    "Duties and fees are included in the product price",
    "Items Total",
    "$ 219.95",
    "Shipping & Handling",
    "$ 0.00",
    "Sales Tax",
    "$ 15.40",
    "Total",
    "$ 235.35",
];

#[test]
fn a_prusa_receipt_from_global_e_reads_its_order_and_names_prusa_research_as_seller() {
    let invoice = invoice(&pdf_of(GLOBAL_E_RUNS));
    assert_eq!(invoice.vendor, Some(Vendor::Prusa));
    assert_eq!(invoice.order_number.as_deref(), Some("GE10000000001NL"));
    assert_eq!(invoice.order_date, NaiveDate::from_ymd_opt(2026, 3, 2));
    assert_eq!(invoice.currency.as_deref(), Some("USD"));
    let lines: Vec<_> = invoice
        .lines
        .iter()
        .map(|line| (line.name.as_str(), line.quantity, line.total))
        .collect();
    assert_eq!(
        lines,
        [
            ("Prusament PETG Color Bundle 3+1 FREE", 1, money("99.99")),
            ("Prusament PETG Prusa Orange 1kg", 2, money("49.98")),
            ("Prusament PLA Starter Bundle", 1, money("59.99")),
            ("Nozzle 0.4mm", 1, money("9.99")),
        ]
    );
    let orange = invoice.lines[1].filament.as_ref().expect("filament");
    assert_eq!(
        (orange.product.as_str(), orange.net_grams, orange.bought_as),
        ("PETG Prusa Orange", Some(money("1000")), BoughtAs::Spool)
    );
    let review = review(&invoice, &catalog()).expect("review");
    assert_eq!(review.order.seller, "Prusa Research");
}

#[test]
fn a_prusament_line_matches_by_name_and_a_bundle_asks_for_each_spools_color() {
    let review = review(&invoice(&pdf_of(GLOBAL_E_RUNS)), &catalog()).expect("review");
    let [bundle, orange, unknown, nozzle] = review.lines.as_slice() else {
        panic!("four lines: {:?}", review.lines);
    };
    match &bundle.found {
        Match::Bundle { candidates } => assert_eq!(
            candidates
                .iter()
                .map(|color| color.id.as_str())
                .collect::<Vec<_>>(),
            [PRUSA_ORANGE],
            "the bundle's spools are chosen from Prusament PETG's colors"
        ),
        other => panic!("a bundle: {other:?}"),
    }
    assert_eq!(
        (bundle.pack, bundle.spools, bundle.price_each),
        (Some(4), Some(4), Some(money("25.00"))),
        "3+1 FREE is four spools sharing $99.99, the free one too"
    );
    match &orange.found {
        Match::Matched { color } => assert_eq!(color.id, PRUSA_ORANGE),
        other => panic!("PETG Prusa Orange matches by name: {other:?}"),
    }
    assert_eq!(
        (orange.spools, orange.price_each),
        (Some(2), Some(money("24.99")))
    );
    assert!(matches!(&unknown.found, Match::Bundle { candidates } if candidates.is_empty()));
    assert_eq!(
        (unknown.pack, unknown.spools, unknown.price_each),
        (None, None, None),
        "a bundle that does not say how many waits for the person's count"
    );
    assert_eq!(nozzle.found, Match::NotFilament);
    assert_eq!(review.spools, 6, "the bundle without a count is left out");
    let answered = serde_json::to_value(unknown).expect("json");
    assert_eq!(
        (
            &answered["match"]["kind"],
            &answered["pack"],
            &answered["spools"],
            &answered["price_each"]
        ),
        (
            &serde_json::json!("bundle"),
            &serde_json::Value::Null,
            &serde_json::Value::Null,
            &serde_json::Value::Null
        ),
        "the page sees a bundle whose count it asks for"
    );
}

#[test]
fn a_global_e_receipt_is_read_only_for_a_prusa_order_with_every_item_whole() {
    let not_prusa: Vec<&str> = GLOBAL_E_RUNS
        .iter()
        .map(|run| match *run {
            "Prusament PETG Color Bundle 3+1 FREE" => "Wool Socks",
            "Prusament PETG Prusa Orange" => "Wool Hat",
            "Prusament PLA Starter Bundle" => "Wool Scarf",
            other => other,
        })
        .collect();
    assert_eq!(
        read(&pdf_of(&not_prusa)),
        Ok(Reading::NoParser(FileKind::Pdf))
    );
    let cut: Vec<&str> = GLOBAL_E_RUNS
        .iter()
        .copied()
        .filter(|run| *run != "$ 9.99")
        .collect();
    assert_eq!(
        read(&pdf_of(&cut)),
        Ok(Reading::NoParser(FileKind::Pdf)),
        "a nozzle without its prices leaves runs over"
    );
    let mut no_subtotal = GLOBAL_E_RUNS.to_vec();
    no_subtotal.remove(
        GLOBAL_E_RUNS
            .iter()
            .position(|run| *run == "$ 99.99")
            .expect("the bundle's prices")
            + 1,
    );
    assert_eq!(
        read(&pdf_of(&no_subtotal)),
        Ok(Reading::NoParser(FileKind::Pdf)),
        "a bundle without its subtotal is not read into the next item"
    );
    let free: Vec<&str> = GLOBAL_E_RUNS
        .iter()
        .map(|run| if *run == "$ 9.99" { "$ 0.00" } else { run })
        .collect();
    let nozzle = &invoice(&pdf_of(&free)).lines[3];
    assert!(nozzle.gift, "a line priced at nothing is a gift");
    let to_europe: Vec<&str> = GLOBAL_E_RUNS
        .iter()
        .map(|run| match *run {
            "US" => "Germany",
            other => other.strip_prefix("$ ").map_or(other, |_| "€ 9.99"),
        })
        .collect();
    assert_eq!(
        invoice(&pdf_of(&to_europe)).currency.as_deref(),
        Some("EUR")
    );
}
