pub fn area() -> serde_json::Value {
    serde_json::json!([[0.1, 0.1], [0.9, 0.1], [0.9, 0.9], [0.1, 0.9]])
}

pub fn picture(scene: usize) -> Vec<u8> {
    let image = image::RgbImage::from_fn(320, 200, |x, y| {
        let level = (70 + x / 4) as u8;
        match scene {
            1 if (140..180).contains(&x) && (80..120).contains(&y) => image::Rgb([255, 12, 30]),
            2 => image::Rgb([4; 3]),
            _ => image::Rgb([level; 3]),
        }
    });
    let mut bytes = vec![];
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 92)
        .encode_image(&image)
        .unwrap();
    bytes
}
