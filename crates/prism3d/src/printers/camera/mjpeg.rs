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
    // Reset only by a whole frame, so a camera that sends bytes but no frames still fails.
    let mut deadline = tokio::time::Instant::now() + WAIT;
    loop {
        let chunk = match tokio::time::timeout_at(deadline, body.next()).await {
            Ok(Some(Ok(chunk))) => chunk,
            _ => return Failure::Unreachable,
        };
        buffer.extend_from_slice(&chunk);
        while let Some(frame) = take_frame(&mut buffer) {
            deadline = tokio::time::Instant::now() + WAIT;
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

/// The first whole JPEG in `buffer`, taken out with everything before it. A frame cut short, whose
/// next start marker comes before its end marker, is dropped.
fn take_frame(buffer: &mut BytesMut) -> Option<Bytes> {
    loop {
        let start = find(buffer, [0xFF, 0xD8])?;
        buffer.advance(start);
        let end = find(&buffer[2..], [0xFF, 0xD9]).map(|at| at + 4);
        let next = find(&buffer[2..], [0xFF, 0xD8]).map(|at| at + 2);
        match (end, next) {
            (Some(end), Some(next)) if next < end => buffer.advance(next),
            (Some(end), _) => return Some(buffer.split_to(end).freeze()),
            (None, _) => return None,
        }
    }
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

    #[test]
    fn a_frame_cut_short_is_dropped_and_the_next_whole_one_kept() {
        let mut buffer = BytesMut::from(&b"\xFF\xD8cut--frame\r\n\r\n\xFF\xD8whole\xFF\xD9"[..]);
        assert_eq!(
            take_frame(&mut buffer).as_deref(),
            Some(&b"\xFF\xD8whole\xFF\xD9"[..])
        );
        assert!(buffer.is_empty());
    }

    /// A camera that answers as MJPEG but sends only part headers, a chunk a second.
    async fn frameless_camera() -> Url {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let stream = || async {
            let chunks = futures::stream::repeat(()).then(|()| async {
                tokio::time::sleep(std::time::Duration::from_secs(1)).await;
                Ok::<_, std::convert::Infallible>(&b"--frame\r\n\r\n"[..])
            });
            axum::response::Response::builder()
                .header("content-type", "multipart/x-mixed-replace; boundary=frame")
                .body(axum::body::Body::from_stream(chunks))
                .unwrap()
        };
        let router = axum::Router::new().route("/", axum::routing::get(stream));
        tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        Url::parse(&format!("http://{address}/")).unwrap()
    }

    #[tokio::test(start_paused = true)]
    async fn a_camera_that_sends_bytes_but_never_a_frame_counts_as_unreachable() {
        let url = frameless_camera().await;
        let (sender, _) = tokio::sync::broadcast::channel(4);
        let feed = Feed::new(sender);
        let failure = read(&reqwest::Client::new(), &url, &feed).await;
        assert_eq!(failure, Failure::Unreachable);
    }
}
