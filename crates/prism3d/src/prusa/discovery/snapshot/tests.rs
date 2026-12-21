use image::{ImageFormat, Rgb, RgbImage, codecs::jpeg::JpegEncoder};
use serde_json::json;

use super::*;

fn key() -> Key {
    Key {
        id: "17".into(),
        organization_id: Some("42".into()),
    }
}

fn info() -> Value {
    json!({
        "printer_id": 17, "camera_id": "cam-1",
        "captured_at": "2026-01-02T03:04:05.123+01:00", "age_seconds": 18
    })
}

fn jpeg(width: u32, height: u32) -> Vec<u8> {
    let pixels = RgbImage::from_pixel(width, height, Rgb([190, 20, 10]));
    let mut bytes = Vec::new();
    JpegEncoder::new(&mut bytes).encode_image(&pixels).unwrap();
    bytes
}

fn reply() -> Value {
    json!({"content": [
        {"type":"image", "mimeType":"image/jpeg", "data": STANDARD.encode(jpeg(12, 9))},
        {"type":"text", "text": info().to_string()}
    ]})
}

fn with_info(info: Value) -> Value {
    let mut result = reply();
    result["content"][1]["text"] = Value::String(info.to_string());
    result
}

#[test]
fn returns_the_picture_without_camera_metadata_or_provider_fields() {
    let mut data = info();
    data["extra"] = json!({"name":"private"});
    let mut result = with_info(data);
    result["isError"] = json!(false);
    result["_meta"] = json!({});
    let mut bytes = jpeg(12, 9);
    // COM length includes the two length bytes, not the marker.
    bytes.splice(2..2, b"\xff\xfe\x00\x09private".iter().copied());
    result["content"][0]["data"] = Value::String(STANDARD.encode(bytes));

    let snapshot = parse(&result, &key()).unwrap();
    assert_eq!(snapshot.captured_at, "2026-01-02T03:04:05.123+01:00");
    assert_eq!(snapshot.age_seconds, 18);
    assert!(!snapshot.jpeg.windows(7).any(|w| w == b"private"));
    let pixels = image::load_from_memory_with_format(&snapshot.jpeg, ImageFormat::Jpeg)
        .unwrap()
        .into_rgb8();
    assert_eq!(pixels.dimensions(), (12, 9));
    assert!(pixels.get_pixel(0, 0)[0] > 170);
}

#[test]
fn accepts_either_block_order_and_exact_string_or_integer_ids() {
    let mut data = info();
    data["printer_id"] = json!("17");
    data["camera_id"] = json!(5);
    data["captured_at"] = json!("2026-01-02T03:04:05Z");
    data["age_seconds"] = json!(0);
    data["isError"] = json!(false);
    for org in [json!(42), json!("42")] {
        data["organization_id"] = org;
        let mut result = with_info(data.clone());
        result["content"].as_array_mut().unwrap().reverse();
        assert_eq!(parse(&result, &key()).unwrap().age_seconds, 0);
    }
    let mut personal = key();
    personal.organization_id = None;
    assert!(parse(&reply(), &personal).is_some());
    assert!(parse(&with_info(data.clone()), &personal).is_none());
    data["organization_id"] = Value::Null;
    assert!(parse(&with_info(data), &personal).is_some());
}

#[test]
fn rejects_errors_and_competing_representations() {
    for field in [
        json!({"isError":true}),
        json!({"isError":"false"}),
        json!({"error":null}),
        json!({"structuredContent":info()}),
    ] {
        let mut result = reply();
        result
            .as_object_mut()
            .unwrap()
            .extend(field.as_object().unwrap().clone());
        assert!(parse(&result, &key()).is_none());
    }
    for index in [0, 1] {
        let mut result = reply();
        result["content"][index]["isError"] = json!(true);
        assert!(parse(&result, &key()).is_none());
    }
    for field in ["error", "isError", "result"] {
        let mut data = info();
        data[field] = json!(true);
        assert!(parse(&with_info(data), &key()).is_none());
    }
}

#[test]
fn needs_exactly_one_image_and_one_text_block() {
    let result = reply();
    let image = &result["content"][0];
    let text = &result["content"][1];
    for content in [
        json!(null),
        json!([]),
        json!([image]),
        json!([text]),
        json!([image, image]),
        json!([text, text]),
        json!([image, text, image]),
        json!([image, text, text]),
        json!([image, text, {"type":"resource"}]),
        json!([image, {"type":"resource", "text":info().to_string()}]),
    ] {
        assert!(parse(&json!({"content":content}), &key()).is_none());
    }
    for (index, field) in [(0, "type"), (0, "mimeType"), (0, "data"), (1, "text")] {
        let mut result = reply();
        result["content"][index]
            .as_object_mut()
            .unwrap()
            .remove(field);
        assert!(parse(&result, &key()).is_none());
    }
}

#[test]
fn rejects_malformed_metadata_including_duplicate_identity_fields() {
    let mut result = reply();
    for text in [
        json!(info()),
        json!("not json"),
        json!(format!("{{\"printer_id\":18,{}", &info().to_string()[1..])),
        json!(format!("{}{}", " ".repeat(MAX_METADATA_BYTES), info())),
    ] {
        result["content"][1]["text"] = text;
        assert!(parse(&result, &key()).is_none());
    }
    for field in ["printer_id", "camera_id", "captured_at", "age_seconds"] {
        let mut data = info();
        data.as_object_mut().unwrap().remove(field);
        assert!(parse(&with_info(data), &key()).is_none());
    }
}

#[test]
fn never_coerces_invalid_or_mismatched_identifiers() {
    for (field, value) in [
        ("printer_id", json!(18)),
        ("printer_id", json!("017")),
        ("printer_id", json!(17.0)),
        ("organization_id", json!("other")),
        ("organization_id", json!(null)),
        ("organization_id", json!(false)),
        ("camera_id", json!(-1)),
        ("camera_id", json!("")),
        ("camera_id", json!("a b")),
        ("camera_id", json!("a".repeat(129))),
    ] {
        let mut data = info();
        data[field] = value;
        assert!(parse(&with_info(data), &key()).is_none());
    }
    let mut invalid = key();
    invalid.organization_id = Some(String::new());
    assert!(parse(&reply(), &invalid).is_none());
}

#[test]
fn normalizes_header_timing_and_accepts_whole_float_seconds() {
    let mut data = info();
    data["captured_at"] = json!("2026-01-02t03:04:05.000+00:00");
    for (age, expected) in [(json!(4.0), 4), (json!(u64::MAX), u64::MAX)] {
        data["age_seconds"] = age;
        let snapshot = parse(&with_info(data.clone()), &key()).unwrap();
        assert_eq!(snapshot.captured_at, "2026-01-02T03:04:05+00:00");
        assert_eq!(snapshot.age_seconds, expected);
    }
}

#[test]
fn requires_an_rfc3339_instant_and_nonnegative_whole_seconds() {
    for stamp in [
        "2026-02-30T02:03:04Z",
        "2026-01-01T02:03:04",
        "2026-01-01 02:03:04Z",
        "2026-01-01T02:03:04−04:00",
        "2026-01-01T02:03:04Z\n",
        &format!("2026-01-01T02:03:04.{}Z", "0".repeat(60)),
    ] {
        let mut data = info();
        data["captured_at"] = json!(stamp);
        assert!(parse(&with_info(data), &key()).is_none());
    }
    for age in [json!(-1), json!(0.5), json!("1"), json!(null), json!(1e30)] {
        let mut data = info();
        data["age_seconds"] = age;
        assert!(parse(&with_info(data), &key()).is_none());
    }
}

#[test]
fn requires_inline_base64_and_a_complete_decodable_jpeg() {
    let mut result = reply();
    result["content"][0]["mimeType"] = json!("image/png");
    assert!(parse(&result, &key()).is_none());
    let mut result = reply();
    let mut truncated = jpeg(12, 9);
    truncated.truncate(truncated.len() - 2);
    for data in [
        String::new(),
        "not base64!".into(),
        "https://example.invalid/image.jpg".into(),
        STANDARD.encode(b"\xff\xd8\xff\x00\xff\xd9"),
        STANDARD.encode(truncated),
    ] {
        result["content"][0]["data"] = Value::String(data);
        assert!(parse(&result, &key()).is_none());
    }
}

#[test]
fn bounds_both_dimensions_before_decoding_pixels() {
    let mut result = reply();
    for (width, height) in [(4097, 1), (1, 4097), (4096, 1)] {
        result["content"][0]["data"] = Value::String(STANDARD.encode(jpeg(width, height)));
        assert_eq!(parse(&result, &key()).is_some(), width == 4096);
    }
}

#[test]
fn bounds_encoded_and_decoded_bytes_even_when_base64_rounds_up() {
    let mut result = reply();
    let mut bytes = jpeg(12, 9);
    // Fill a valid JPEG with legal comment segments up to the byte limit.
    let mut padding = Vec::new();
    while bytes.len() + padding.len() < MAX_JPEG_BYTES {
        let size = (MAX_JPEG_BYTES - bytes.len() - padding.len()).min(65536);
        padding.extend([0xff, 0xfe]);
        padding.extend(((size - 2) as u16).to_be_bytes());
        padding.resize(padding.len() + size - 4, 0);
    }
    bytes.splice(2..2, padding);
    for extra in 0..=3 {
        result["content"][0]["data"] = Value::String(STANDARD.encode(&bytes));
        assert_eq!(parse(&result, &key()).is_some(), extra == 0);
        bytes.insert(2, 0xff);
    }
}
