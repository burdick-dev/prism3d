//! The slicer's thumbnail for a file, from Moonraker's file metadata. Its path is relative to the
//! file's folder under `gcodes`.

use serde::Deserialize;

use super::request;
use crate::printers::plate_image::Image;
use crate::printers::plate_image::MAX_BYTES;

/// The largest thumbnail the slicer put in `file`, as a PNG or JPEG.
pub async fn thumbnail(
    http: &reqwest::Client,
    address: &str,
    token: Option<&str>,
    file: &str,
) -> Option<Image> {
    let mut url = url::Url::parse(&format!("{address}/server/files/metadata")).ok()?;
    url.query_pairs_mut().append_pair("filename", file);
    let response = request(http, url.as_str(), token).send().await.ok()?;
    let metadata: Metadata = response.error_for_status().ok()?.json().await.ok()?;
    let largest = metadata
        .result
        .thumbnails
        .into_iter()
        .filter(|thumbnail| thumbnail.size.is_none_or(|size| size <= MAX_BYTES as u64))
        .max_by_key(|thumbnail| thumbnail.width)?;
    let folder = file.rsplit_once('/').map_or("", |(folder, _)| folder);
    let mut url = url::Url::parse(&format!("{address}/server/files/gcodes")).ok()?;
    {
        let mut segments = url.path_segments_mut().ok()?;
        for segment in folder.split('/').chain(largest.relative_path.split('/')) {
            if segment.is_empty() || segment == "." || segment == ".." {
                continue;
            }
            segments.push(segment);
        }
    }
    let response = request(http, url.as_str(), token).send().await.ok()?;
    if response
        .content_length()
        .is_some_and(|length| length > MAX_BYTES as u64)
    {
        return None;
    }
    let bytes = response.error_for_status().ok()?.bytes().await.ok()?;
    Image::new(bytes)
}

#[derive(Deserialize)]
struct Metadata {
    result: Thumbnails,
}

#[derive(Deserialize)]
struct Thumbnails {
    #[serde(default)]
    thumbnails: Vec<Thumbnail>,
}

#[derive(Deserialize)]
struct Thumbnail {
    width: u32,
    size: Option<u64>,
    relative_path: String,
}
