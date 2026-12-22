//! Reads an MJPEG camera: one `multipart/x-mixed-replace` response, cut into JPEG frames at their
//! start and end markers, so the camera's own part headers do not matter.

use bytes::Buf;
use bytes::Bytes;
use bytes::BytesMut;
use futures::StreamExt;
use url::Url;

use super::WAIT;
use super::credentials;
use super::failure::Failure;
use super::failure::Problem;
use super::pieces::Feed;
use super::pieces::Keep;
use super::pieces::Piece;
use super::shown;
use super::still::Still;

/// The largest frame Prism3D waits for; past this, what is buffered is dropped.
const LARGEST_FRAME: usize = 8 * 1024 * 1024;

/// Where camera-streamer and v4l2-mpp serve MJPEG, beside the WebRTC page that Moonraker lists.
const STREAMS_BESIDE_A_PAGE: [&str; 2] = ["stream.mjpg", "stream"];

/// Reads the camera at `url` into `feed` until it fails, and says why.
pub(super) async fn read(http: &reqwest::Client, url: &Url, feed: &Feed, testing: bool) -> Failure {
    match stream(http, url, feed, testing).await {
        Ok(()) => Failure::Unreachable,
        Err(problem) if testing => problem.failure,
        Err(problem) => problem.logged(url),
    }
}

/// Unlike a manually entered page, only request the validated stream itself.
/// No proxy, redirects, credentials, sibling guesses or logged URL.
pub(super) async fn discovered(url: &Url, peer: std::net::IpAddr, feed: &Feed) -> Failure {
    let Some(client) = super::pinned_http(url, peer) else {
        return Failure::Unsupported;
    };
    let Ok(http) = client.build() else {
        return Failure::Unreachable;
    };
    let Ok(response) = get(&http, url.clone(), None).await else {
        return Failure::Unreachable;
    };
    if answer(&response) != Answer::Stream {
        return Failure::Unsupported;
    }
    frames(response, feed)
        .await
        .map_or_else(|problem| problem.failure, |()| Failure::Unreachable)
}

/// What a camera's response is.
#[derive(Debug, PartialEq, Eq)]
enum Answer {
    Stream,
    Page,
    Other(String),
}

fn answer(response: &reqwest::Response) -> Answer {
    let kind = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .trim_start()
        .to_ascii_lowercase();
    if kind.starts_with("multipart/") {
        Answer::Stream
    } else if kind.starts_with("text/html") {
        Answer::Page
    } else {
        Answer::Other(kind)
    }
}

/// Asks for `url`, signed in as `user`.
async fn get(
    http: &reqwest::Client,
    url: Url,
    user: Option<&(String, String)>,
) -> Result<reqwest::Response, Problem> {
    let mut request = http.get(url);
    if let Some((username, password)) = user {
        request = request.basic_auth(username, Some(password));
    }
    match tokio::time::timeout(WAIT, request.send()).await {
        Ok(Ok(response)) if response.status().is_success() => Ok(response),
        Ok(Ok(response)) => Err(Problem::new(Failure::Unreachable, response.status())),
        Ok(Err(error)) => Err(Problem::new(Failure::Unreachable, error.without_url())),
        Err(_) => Err(Problem::new(
            Failure::Unreachable,
            format!("no answer in {WAIT:?}"),
        )),
    }
}

/// The camera's MJPEG response. An address that gives a web page, such as the WebRTC page
/// Moonraker lists for camera-streamer, is tried for a stream beside it.
async fn open(
    http: &reqwest::Client,
    url: &Url,
    testing: bool,
) -> Result<reqwest::Response, Problem> {
    let (bare, user) = credentials(url);
    let response = get(http, bare.clone(), user.as_ref()).await?;
    match answer(&response) {
        Answer::Stream => return Ok(response),
        Answer::Other(kind) => {
            return Err(Problem::new(
                Failure::Unsupported,
                format!("answered {kind:?}"),
            ));
        }
        Answer::Page => {}
    }
    for beside in STREAMS_BESIDE_A_PAGE {
        let Ok(stream) = bare.join(beside) else {
            continue;
        };
        if let Ok(response) = get(http, stream.clone(), user.as_ref()).await
            && answer(&response) == Answer::Stream
        {
            if !testing {
                tracing::info!(camera = %shown(url), stream = %shown(&stream), "camera page led to its stream");
            }
            return Ok(response);
        }
    }
    Err(Problem::new(
        Failure::Page,
        "answered with a web page and no stream beside it",
    ))
}

async fn stream(
    http: &reqwest::Client,
    url: &Url,
    feed: &Feed,
    testing: bool,
) -> Result<(), Problem> {
    let response = open(http, url, testing).await?;
    frames(response, feed).await
}

async fn frames(response: reqwest::Response, feed: &Feed) -> Result<(), Problem> {
    let mut body = response.bytes_stream();
    let mut buffer = BytesMut::new();
    // Reset only by a whole frame, so a camera that sends bytes but no frames still fails.
    let mut started = tokio::time::Instant::now();
    loop {
        let deadline = started + WAIT;
        let chunk = match tokio::time::timeout_at(deadline, body.next()).await {
            Ok(Some(Ok(chunk))) => chunk,
            Ok(Some(Err(error))) => {
                return Err(Problem::new(Failure::Unreachable, error.without_url()));
            }
            Ok(None) => return Err(Problem::new(Failure::Unreachable, "the stream ended")),
            Err(_) => {
                let detail = format!("no whole frame in {WAIT:?}");
                return Err(Problem::new(Failure::Unreachable, detail));
            }
        };
        buffer.extend_from_slice(&chunk);
        let received = tokio::time::Instant::now();
        while let Some(frame) = take_frame(&mut buffer) {
            feed.keep_since(started, Still::Jpeg(frame.clone()));
            started = received;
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
pub(super) fn take_frame(buffer: &mut BytesMut) -> Option<Bytes> {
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

    #[tokio::test]
    async fn discovered_streams_still_relay_frames_but_do_not_follow_redirects() {
        use axum::{Router, response::Redirect, routing::get};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let peer = listener.local_addr().unwrap();
        let stream = get(|| async {
            (
                [("content-type", "multipart/x-mixed-replace; boundary=frame")],
                &b"--frame\r\n\r\n\xff\xd8frame\xff\xd9"[..],
            )
        });
        let app = Router::new().route("/webcam/stream.mjpg", stream).route(
            "/redirect",
            get(|| async { Redirect::temporary("/webcam/stream.mjpg") }),
        );
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        for (path, shows) in [("/webcam/stream.mjpg", true), ("/redirect", false)] {
            let feed = Feed::new();
            let url = Url::parse(&format!("http://{peer}{path}")).unwrap();
            discovered(&url, peer.ip(), &feed).await;
            assert_eq!(feed.showing(), shows);
        }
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

    #[tokio::test]
    async fn a_camera_that_never_answers_cannot_supply_a_new_picture() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = Url::parse(&format!("http://{}/stream", listener.local_addr().unwrap())).unwrap();
        let feed = Feed::new();
        let http = reqwest::Client::builder().no_proxy().build().unwrap();
        let mut request = Box::pin(read(&http, &url, &feed, false));
        let (_socket, _) = tokio::select! {
            result = listener.accept() => result.unwrap(),
            failure = &mut request => panic!("unexpected early failure: {failure:?}"),
        };
        // Don't let virtual time advance while the OS is still connecting.
        tokio::time::pause();
        tokio::time::advance(WAIT).await;
        assert_eq!(request.await, Failure::Unreachable);
        assert!(feed.still().is_none());
    }

    #[tokio::test(start_paused = true)]
    async fn a_camera_that_sends_bytes_but_never_a_frame_counts_as_unreachable() {
        let url = frameless_camera().await;
        let feed = Feed::new();
        let failure = read(&reqwest::Client::new(), &url, &feed, false).await;
        assert_eq!(failure, Failure::Unreachable);
    }
}
