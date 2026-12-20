use std::io::Cursor;

use image::DynamicImage;
use image::ImageFormat;
use image::RgbImage;
use rust_decimal::Decimal;
use serde_json::Value;
use serde_json::json;

use super::Content;
use super::Found;
use super::Nothing;
use super::content;
use super::photo::LONGEST_SIDE;
use super::schema;
use crate::invoice::Refusal;
use crate::spool::BoughtAs;

/// A one-page PDF drawing `run` in Helvetica, or a blank page when `run` is none.
fn pdf(run: Option<&str>) -> Vec<u8> {
    let content = run.map_or_else(String::new, |run| {
        format!("BT /F1 8 Tf 40 800 Td ({run}) Tj ET")
    });
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Kids [4 0 R] /Count 1 >>".to_string(),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>"
            .to_string(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] \
         /Resources << /Font << /F1 3 0 R >> >> /Contents 5 0 R >>"
            .to_string(),
        format!(
            "<< /Length {} >>\nstream\n{content}\nendstream",
            content.len()
        ),
    ];
    let mut file = b"%PDF-1.7\n".to_vec();
    let mut offsets = Vec::new();
    for (at, object) in objects.iter().enumerate() {
        offsets.push(file.len());
        file.extend(format!("{} 0 obj\n{object}\nendobj\n", at + 1).into_bytes());
    }
    let xref = file.len();
    file.extend(b"xref\n0 6\n0000000000 65535 f \n");
    for offset in offsets {
        file.extend(format!("{offset:010} 00000 n \n").into_bytes());
    }
    file.extend(
        format!("trailer\n<< /Size 6 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n").into_bytes(),
    );
    file
}

fn png(width: u32, height: u32) -> Vec<u8> {
    let photo = DynamicImage::ImageRgb8(RgbImage::from_pixel(width, height, [200, 120, 40].into()));
    let mut file = Cursor::new(Vec::new());
    photo.write_to(&mut file, ImageFormat::Png).expect("png");
    file.into_inner()
}

fn image_of(content: Content) -> (&'static str, DynamicImage) {
    let Content::Image { media_type, data } = content else {
        panic!("not an image: {content:?}");
    };
    (media_type, image::load_from_memory(&data).expect("decodes"))
}

#[test]
fn a_small_photo_is_sent_as_it_is() {
    let file = png(800, 600);
    assert_eq!(
        content(&file),
        Ok(Content::Image {
            media_type: "image/png",
            data: file.clone(),
        })
    );
}

#[test]
fn a_large_photo_is_scaled_to_fit_and_sent_as_a_jpeg() {
    let (media_type, sent) = image_of(content(&png(4032, 3024)).expect("content"));
    assert_eq!(media_type, "image/jpeg");
    assert_eq!((sent.width(), sent.height()), (LONGEST_SIDE, 1500));
    let (_, tall) = image_of(content(&png(1000, 3000)).expect("content"));
    assert_eq!(tall.height(), LONGEST_SIDE);
}

#[test]
fn a_photo_that_cannot_be_decoded_here_is_sent_as_it_is() {
    let heic = b"\0\0\0\x18ftypheic\0\0\0\0mif1heic".to_vec();
    assert_eq!(
        content(&heic),
        Ok(Content::Image {
            media_type: "image/heic",
            data: heic.clone(),
        })
    );
}

#[test]
fn a_pdf_is_sent_as_its_text_or_as_itself_when_it_has_none() {
    assert_eq!(
        content(&pdf(Some("Polymaker PolyTerra PLA x2 39.98"))),
        Ok(Content::Text(
            "Polymaker PolyTerra PLA x2 39.98".to_string()
        ))
    );
    let scan = pdf(None);
    assert_eq!(content(&scan), Ok(Content::Pdf(scan.clone())));
}

#[test]
fn an_email_is_sent_as_its_sender_subject_date_body_and_attached_text() {
    let email = b"From: Orders <orders@example.com>\r\nSubject: Your order 1001\r\n\
Date: Tue, 1 Dec 2026 10:00:00 +0000\r\nContent-Type: text/plain\r\n\r\n\
PolyTerra PLA   Charcoal\r\n\r\nTotal 19.99\r\n";
    assert_eq!(
        content(email),
        Ok(Content::Text(
            "From: orders@example.com\nSubject: Your order 1001\nDate: 2026-12-01\n\
PolyTerra PLA Charcoal\nTotal 19.99"
                .to_string()
        ))
    );
}

#[test]
fn an_attached_pdfs_text_is_sent_after_the_body() {
    use base64::Engine;
    let attached = base64::engine::general_purpose::STANDARD.encode(pdf(Some("Order PM-2")));
    let email = format!(
        "From: orders@example.com\r\nSubject: Invoice\r\nMIME-Version: 1.0\r\n\
Content-Type: multipart/mixed; boundary=b\r\n\r\n--b\r\nContent-Type: text/plain\r\n\r\n\
See attached.\r\n--b\r\nContent-Type: application/pdf\r\n\
Content-Disposition: attachment; filename=invoice.pdf\r\n\
Content-Transfer-Encoding: base64\r\n\r\n{attached}\r\n--b--\r\n"
    );
    assert_eq!(
        content(email.as_bytes()),
        Ok(Content::Text(
            "From: orders@example.com\nSubject: Invoice\nSee attached.\nOrder PM-2".to_string()
        ))
    );
}

#[test]
fn a_photo_is_named_by_its_own_kind() {
    for (file, media_type) in [
        (b"\xFF\xD8\xFF not decoded".to_vec(), "image/jpeg"),
        (b"GIF89a not decoded".to_vec(), "image/gif"),
        (b"RIFF\0\0\0\0WEBP not decoded".to_vec(), "image/webp"),
    ] {
        let Ok(Content::Image {
            media_type: sent,
            data,
        }) = content(&file)
        else {
            panic!("not an image: {media_type}");
        };
        assert_eq!((sent, data), (media_type, file));
    }
}

#[test]
fn a_heavy_photo_of_few_pixels_is_sent_again_as_a_jpeg_at_its_size() {
    let photo = DynamicImage::ImageRgb8(RgbImage::from_fn(1200, 1200, |x, y| {
        [(x * 7 + y * 13) as u8, (x * y) as u8, (x ^ y) as u8].into()
    }));
    // Padding after a PNG's end makes it heavy without more pixels.
    let mut png = Cursor::new(Vec::new());
    photo.write_to(&mut png, ImageFormat::Png).expect("png");
    let mut png = png.into_inner();
    png.resize(super::photo::MOST_BYTES + 1, 0);
    let (media_type, sent) = image_of(content(&png).expect("content"));
    assert_eq!(media_type, "image/jpeg");
    assert_eq!((sent.width(), sent.height()), (1200, 1200));
}

#[test]
fn a_transparent_photo_is_shrunk_onto_a_white_page() {
    let clear = image::RgbaImage::from_pixel(2400, 100, [0, 0, 0, 0].into());
    let mut file = Cursor::new(Vec::new());
    DynamicImage::ImageRgba8(clear)
        .write_to(&mut file, ImageFormat::Png)
        .expect("png");
    let (_, sent) = image_of(content(&file.into_inner()).expect("content"));
    let image::Rgb([red, green, blue]) = sent.to_rgb8().get_pixel(10, 10).to_owned();
    assert!(
        red > 245 && green > 245 && blue > 245,
        "{red} {green} {blue}"
    );
}

/// A PNG's signature and header, declaring `width` by `height` pixels it does not hold.
fn declared_png(width: u32, height: u32) -> Vec<u8> {
    fn crc(bytes: &[u8]) -> u32 {
        let mut crc = !0u32;
        for byte in bytes {
            crc ^= u32::from(*byte);
            for _ in 0..8 {
                crc = (crc >> 1) ^ (0xEDB8_8320 & (crc & 1).wrapping_neg());
            }
        }
        !crc
    }
    let mut header = b"IHDR".to_vec();
    header.extend(width.to_be_bytes());
    header.extend(height.to_be_bytes());
    header.extend([8, 6, 0, 0, 0]);
    let mut file = b"\x89PNG\r\n\x1a\n".to_vec();
    file.extend(13u32.to_be_bytes());
    file.extend(&header);
    file.extend(crc(&header).to_be_bytes());
    file
}

#[test]
fn a_photo_that_would_decode_too_large_is_sent_as_it_is_without_decoding() {
    for (width, height) in [(60_000, 60_000), (12_000, 12_000)] {
        let file = declared_png(width, height);
        assert_eq!(
            content(&file),
            Ok(Content::Image {
                media_type: "image/png",
                data: file.clone(),
            }),
            "{width}x{height}"
        );
    }
}

#[test]
fn a_file_no_reader_takes_is_refused() {
    assert_eq!(content(b"plain words"), Err(Refusal::NotSupported));
    assert_eq!(content(b"%PDF-1.7 broken"), Err(Refusal::Unreadable));
    let large = vec![0; crate::invoice::MAX_FILE + 1];
    assert_eq!(content(&large), Err(Refusal::TooLarge));
}

#[test]
fn long_text_is_cut_at_a_character() {
    let lines = vec![format!("a{}", "é".repeat(super::MOST_TEXT))];
    let text = super::capped(&lines);
    assert!(text.len() <= super::MOST_TEXT);
    assert!(text.chars().skip(1).all(|letter| letter == 'é'));
}

/// Every object in the schema names all its properties as required and allows no others, as
/// strict structured output needs.
#[test]
fn every_field_of_the_schema_is_required() {
    fn check(value: &Value) {
        if let Some(properties) = value.get("properties").and_then(Value::as_object) {
            let required: Vec<&str> = value["required"]
                .as_array()
                .expect("required")
                .iter()
                .filter_map(Value::as_str)
                .collect();
            let named: Vec<&str> = properties.keys().map(String::as_str).collect();
            assert_eq!(required, named);
            assert_eq!(value["additionalProperties"], false);
        }
        match value {
            Value::Object(fields) => fields.values().for_each(check),
            Value::Array(items) => items.iter().for_each(check),
            _ => {}
        }
    }
    check(&schema());
}

fn found(value: Value) -> Found {
    serde_json::from_value(value).expect("found")
}

fn answer(lines: Value) -> Value {
    json!({ "purchase": true, "seller": "  Polymaker  Store ", "order_number": "PM-1",
            "order_date": "2026-12-01", "invoice_date": "1 Dec", "currency": "usd",
            "lines": lines })
}

#[test]
fn an_answer_gives_the_invoice_a_parser_would() {
    let answer = answer(json!([
        { "name": "PolyTerra PLA", "detail": "Charcoal Black / 1 kg", "sku": null,
          "quantity": 2, "total": 39.98, "gift": false,
          "filament": { "brand": "Polymaker", "product": "PolyTerra PLA",
                        "color": "Charcoal Black", "code": null, "bought_as": "refill",
                        "net_grams": 1000, "pack": null, "bundle": false } },
        { "name": "Sticker", "detail": null, "sku": null, "quantity": 1, "total": 5,
          "gift": true, "filament": null },
        { "name": "Nozzle", "detail": null, "sku": null, "quantity": 1, "total": 12.5,
          "gift": false, "filament": { "brand": " ", "product": "x", "color": null,
          "code": null, "bought_as": null, "net_grams": 0, "pack": 2, "bundle": false } },
    ]));
    let invoice = found(answer).invoice().expect("invoice");
    assert_eq!(invoice.vendor, None);
    assert_eq!(invoice.seller, "Polymaker Store");
    assert_eq!(invoice.order_number.as_deref(), Some("PM-1"));
    assert_eq!(
        invoice.order_date.map(|date| date.to_string()).as_deref(),
        Some("2026-12-01")
    );
    assert_eq!(invoice.invoice_date, None);
    assert_eq!(invoice.currency.as_deref(), Some("USD"));
    let [plain, gift, nozzle] = invoice.lines.as_slice() else {
        panic!("three lines: {:?}", invoice.lines);
    };
    assert_eq!(plain.total, Decimal::new(3998, 2));
    assert_eq!(plain.quantity, 2);
    let filament = plain.filament.as_ref().expect("filament");
    assert_eq!(filament.bought_as, BoughtAs::Refill);
    assert_eq!(filament.net_grams, Some(Decimal::ONE_THOUSAND));
    assert_eq!(filament.pack, Some(1));
    assert_eq!((gift.gift, gift.total), (true, Decimal::ZERO));
    assert_eq!(nozzle.filament, None);
}

#[test]
fn a_line_an_invoice_could_not_hold_is_left_out() {
    let line = |quantity: Value, total: Value| {
        json!({ "name": "PLA", "detail": null, "sku": null, "quantity": quantity,
                "total": total, "gift": false, "filament": null })
    };
    let answer = answer(json!([
        line(json!(0), json!(1)),
        line(json!(1.5), json!(1)),
        line(json!(10_000), json!(1)),
        line(json!(1), json!(-2)),
        line(json!(1), Value::Null),
        { "name": " ", "quantity": 1, "total": 1 },
        line(json!(3), json!(20)),
    ]));
    let invoice = found(answer).invoice().expect("invoice");
    assert_eq!(invoice.lines.len(), 1);
    assert_eq!(invoice.lines[0].quantity, 3);
    assert_eq!(invoice.seller, "Polymaker Store");
}

#[test]
fn an_answer_with_no_purchase_or_no_lines_gives_no_invoice() {
    assert_eq!(
        found(json!({ "purchase": false })).invoice(),
        Err(Nothing::NoPurchase)
    );
    assert_eq!(found(json!({})).invoice(), Err(Nothing::NoPurchase));
    assert_eq!(found(answer(json!([]))).invoice(), Err(Nothing::NoItems));
    let unnamed =
        json!({ "purchase": true, "lines": [{ "name": "PLA", "quantity": 1, "total": 3 }] });
    assert_eq!(found(unnamed).invoice().expect("invoice").seller, "");
}
