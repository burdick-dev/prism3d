//! Reads an MJPEG camera: one `multipart/x-mixed-replace` response, cut into JPEG frames at their
//! start and end markers, so the camera's own part headers do not matter.

use bytes::Buf;
use bytes::Bytes;
use bytes::BytesMut;
use futures::StreamExt;
use url::Url;

use super::WAIT;
use super::credentials;
use super::feed::Failure;
use super::feed::Feed;
use super::feed::Keep;
use super::feed::Piece;

/// The largest frame Prism3D waits for; past this, what is buffered is dropped.
const LARGEST_FRAME: usize = 8 * 1024 * 1024;

/// Reads the camera at `url` into `feed` until it fails, and says why.
pub(super) async fn read(http: &reqwest::Client, url: &Url, feed: &Feed) -> Failure {
    let (bare, user) = credentials(url);
    let mut request = http.get(bare);
    if let Some((username, password)) = user {
        request = request.basic_auth(username, Some(password));
    }
    let response = match tokio::time::timeout(WAIT, request.send()).await {
        Ok(Ok(response)) if response.status().is_success() => response,
        _ => return Failure::Unreachable,
    };
    let multipart = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.trim_start().starts_with("multipart/"));
    if !multipart {
        return Failure::Unsupported;
    }
    let mut body = response.bytes_stream();
    let mut buffer = BytesMut::new();
    loop {
        let chunk = match tokio::time::timeout(WAIT, body.next()).await {
            Ok(Some(Ok(chunk))) => chunk,
            _ => return Failure::Unreachable,
        };
        buffer.extend_from_slice(&chunk);
        while let Some(frame) = take_frame(&mut buffer) {
            feed.send(
                Piece::Frame {
                    bytes: frame,
                    key: true,
                },
                Keep::After(0),
            );
        }
        if buffer.len() > LARGEST_FRAME {
            buffer.clear();
        }
    }
}

fn find(data: &[u8], marker: [u8; 2]) -> Option<usize> {
    data.windows(2).position(|pair| pair == marker)
}

/// The first whole JPEG in `buffer`, taken out with everything before it.
fn take_frame(buffer: &mut BytesMut) -> Option<Bytes> {
    let start = find(buffer, [0xFF, 0xD8])?;
    let end = start + 2 + find(&buffer[start + 2..], [0xFF, 0xD9])? + 2;
    buffer.advance(start);
    Some(buffer.split_to(end - start).freeze())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_are_cut_at_their_markers_whatever_the_part_headers_say() {
        let mut buffer = BytesMut::from(
            &b"--frame\r\nContent-Type: image/jpeg\r\n\r\n\xFF\xD8one\xFF\xD9\r\n--frame\r\n\r\n\xFF\xD8tw"[..],
        );
        assert_eq!(
            take_frame(&mut buffer).as_deref(),
            Some(&b"\xFF\xD8one\xFF\xD9"[..])
        );
        assert_eq!(take_frame(&mut buffer), None);
        buffer.extend_from_slice(b"o\xFF\xD9");
        assert_eq!(
            take_frame(&mut buffer).as_deref(),
            Some(&b"\xFF\xD8two\xFF\xD9"[..])
        );
    }
}
