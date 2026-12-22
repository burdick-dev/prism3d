use std::convert::Infallible;
use std::net::Ipv4Addr;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use axum::Router;
use axum::body::Body;
use axum::http::{HeaderMap, Uri};
use axum::response::{IntoResponse, Redirect};
use axum::routing::{MethodRouter, get};
use base64::{Engine, engine::general_purpose::STANDARD};
use futures::StreamExt;
use image::{Rgb, RgbImage, codecs::jpeg::JpegEncoder};
use tokio::net::TcpListener;
use tokio::sync::mpsc;

use super::*;
use crate::jpeg::MAX_SIDE;
use crate::printers::camera::queue::Read;

#[test]
fn saves_camera_names_and_unicast_without_looking_them_up() {
    for url in [
        "http://webcam/",
        "https://cam-1.example.invalid.:8443/photo.jpg",
        "http://user:pass@printer.local:8080/?action=snapshot",
        "http://10.0.0.3",
        "https://172.16.0.2",
        "http://192.168.0.150",
        "http://100.99.0.1",
        "http://[::ffff:192.168.1.1]",
        "https://[fd00::5]",
        "https://[2001:db8::1]",
    ] {
        assert!(allowed(&Url::parse(url).unwrap()), "{url}");
    }
}

#[test]
fn rejects_bad_hosts_and_metadata_aliases_before_lookup() {
    for name in [
        "a..b",
        "-camera",
        "camera-",
        "camera:0",
        "localHost.",
        "test.localhost",
        "localhost.localdomain",
        "localhost6.localdomain6",
        "ip6-localhost",
        "metadata",
        "metadata.google.internal.",
        "%6Detadata.goog",
        "instance-data.ec2.internal",
        "metadata.tencentyun.com",
        "0",
        "0.1.2.3",
        "127.1",
        "0177.0.0.1",
        "2130706433",
        "0x7f000001",
        "169.254.0.1",
        "0xa9fea9fe",
        "100.100.100.200",
        "168.63.129.16",
        "224.0.0.1",
        "255.255.255.255",
        "[::]",
        "[::1]",
        "[::127.0.0.1]",
        "[::ffff:127.0.0.1]",
        "[::ffff:a9fe:a9fe]",
        "[::ffff:100.100.100.200]",
        "[fe80::1]",
        "[ff02::1]",
        "[fd00:ec2::254]",
        "[fd20:ce::254]",
        "[64:ff9b::a9fe:a9fe]",
        "[2002:7f00:1::]",
    ] {
        assert!(
            !allowed(&Url::parse(&format!("http://{name}/")).unwrap()),
            "{name}"
        );
    }
    assert!(!allowed(&Url::parse("rtsp://camera/").unwrap()));
}

fn jpeg(width: u32, height: u32) -> Vec<u8> {
    let pixels = RgbImage::from_pixel(width, height, Rgb([200, 20, 10]));
    let mut bytes = Vec::new();
    JpegEncoder::new(&mut bytes).encode_image(&pixels).unwrap();
    bytes.splice(2..2, b"\xff\xfe\x00\x09private".iter().copied());
    bytes
}

/// Only substitute the loopback transport after target validation. A second
/// DNS lookup for the fixture hostname would not reach this listener.
async fn fixture(routes: MethodRouter) -> Url {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let url = Url::parse(&format!("http://camera.invalid:{port}/photo?size=small")).unwrap();
    assert!(allowed(&url));
    let app = Router::new().fallback_service(routes);
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    url
}

async fn playback(url: &Url, feed: &Feed) -> Failure {
    poll(url, Ipv4Addr::LOCALHOST.into(), feed).await
}

async fn photo(n: u32) -> impl IntoResponse {
    if n == 0 {
        // A slow first photo must not cause catch-up requests.
        tokio::time::pause();
        tokio::time::advance(3 * PERIOD).await;
        tokio::time::resume();
    }
    (
        [(header::CONTENT_TYPE, "Image/JPEG; charset=binary")],
        jpeg(12 + n, 9),
    )
}

#[tokio::test]
async fn a_poll_already_in_flight_is_not_a_fresh_picture() {
    let (tx, mut requests) = mpsc::unbounded_channel();
    let count = Arc::new(AtomicU32::new(0));
    let url = fixture(get(move || {
        let n = count.fetch_add(1, Ordering::Relaxed);
        let (release, wait) = tokio::sync::oneshot::channel();
        tx.send(release).unwrap();
        async move {
            wait.await.unwrap();
            ([(header::CONTENT_TYPE, "image/jpeg")], jpeg(12 + n, 9))
        }
    }))
    .await;
    let feed = Feed::new();
    let verify = async {
        let first = requests.recv().await.unwrap();
        let triggered = Instant::now();
        first.send(()).unwrap();
        let next = feed.picture_after(triggered);
        tokio::pin!(next);
        let second = tokio::select! {
            _ = &mut next => panic!("used an earlier request"),
            second = requests.recv() => second.unwrap(),
        };
        second.send(()).unwrap();
        let bytes = next.await.unwrap().jpeg().unwrap();
        assert_eq!(image::load_from_memory(&bytes).unwrap().width(), 13);
    };
    tokio::select! {
        failure = playback(&url, &feed) => panic!("relay stopped: {failure:?}"),
        result = timeout(WAIT,verify) => result.unwrap(),
    }
}

#[tokio::test]
async fn shares_only_pixels_at_the_camera_cadence_with_explicit_basic_credentials() {
    let (tx, mut calls) = mpsc::unbounded_channel();
    let count = Arc::new(AtomicU32::new(0));
    let mut url = fixture(get(move |uri: Uri, headers: HeaderMap| {
        tx.send((Instant::now(), uri, headers)).unwrap();
        photo(count.fetch_add(1, Ordering::Relaxed))
    }))
    .await;
    url.set_username("u%40").unwrap();
    url.set_password(Some("p%3A")).unwrap();
    let expected_auth = format!("Basic {}", STANDARD.encode("u@:p:"));
    let feed = Feed::new();
    let (_, mut reader) = feed.subscribe();
    let relay = playback(&url, &feed);
    tokio::pin!(relay);
    let mut times = Vec::new();
    for n in 0..3 {
        let piece = tokio::select! {
            failure = &mut relay => panic!("relay stopped: {failure:?}"),
            piece = reader.read() => piece,
        };
        let Read::Piece(Piece::Frame { bytes, key: true }) = piece else {
            panic!("expected a key frame");
        };
        assert!(!bytes.windows(7).any(|w| w == b"private"));
        let pixels = image::load_from_memory(&bytes).unwrap().into_rgb8();
        assert_eq!(pixels.dimensions(), (12 + n, 9));
        assert!(pixels.get_pixel(0, 0)[0] > 170);
        assert_eq!(feed.still().unwrap().jpeg().unwrap(), bytes);
        let (head, _) = feed.subscribe();
        assert!(matches!(&head[..], [Piece::Frame { bytes: b, key: true }] if b == &bytes));
        let (time, uri, headers) = calls.try_recv().unwrap();
        times.push(time);
        assert_eq!(uri, "/photo?size=small");
        assert_eq!(
            headers[header::HOST],
            format!("camera.invalid:{}", url.port().unwrap())
        );
        assert_eq!(headers[header::ACCEPT], "image/jpeg");
        assert!(
            headers[header::AUTHORIZATION] == expected_auth,
            "expected Basic authentication with the decoded camera credentials"
        );
    }
    assert!(times[2] - times[1] >= Duration::from_millis(900));
}

#[tokio::test]
async fn an_untrusted_https_camera_never_completes_the_handshake() {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let url = Url::parse(&format!("https://user@camera.invalid:{port}/photo")).unwrap();
    assert!(allowed(&url));
    let key = rcgen::generate_simple_self_signed(vec!["camera.invalid".into()]).unwrap();
    let provider = rustls::crypto::aws_lc_rs::default_provider();
    let config = rustls::ServerConfig::builder_with_provider(provider.into())
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(
            vec![key.cert.der().clone()],
            rustls::pki_types::PrivatePkcs8KeyDer::from(key.signing_key.serialize_der()).into(),
        )
        .unwrap();
    let server = async {
        let (stream, _) = listener.accept().await.unwrap();
        let tls = tokio_rustls::TlsAcceptor::from(Arc::new(config));
        assert!(tls.accept(stream).await.is_err());
    };
    let feed = Feed::new();
    let (failure, handshake) = tokio::join!(playback(&url, &feed), timeout(WAIT, server));
    handshake.unwrap();
    assert_eq!(failure, Failure::Unreachable);
    assert!(!feed.showing());
}

#[tokio::test]
async fn a_redirect_never_forwards_credentials_even_to_the_same_host() {
    let (tx, mut calls) = mpsc::unbounded_channel();
    let mut url = fixture(get(move |uri: Uri| {
        tx.send(uri).unwrap();
        async { Redirect::temporary("/next") }
    }))
    .await;
    url.set_username("operator").unwrap();
    let feed = Feed::new();
    assert_eq!(playback(&url, &feed).await, Failure::Unreachable);
    assert_eq!(calls.try_recv().unwrap(), "/photo?size=small");
    assert!(calls.try_recv().is_err());
    assert!(!feed.showing());
}

#[tokio::test]
async fn a_camera_rejection_stops_after_one_anonymous_request() {
    let (tx, mut calls) = mpsc::unbounded_channel();
    let url = fixture(get(move |headers: HeaderMap| {
        tx.send(headers).unwrap();
        async { StatusCode::UNAUTHORIZED }
    }))
    .await;
    assert_eq!(playback(&url, &Feed::new()).await, Failure::Unreachable);
    assert!(
        !calls
            .try_recv()
            .unwrap()
            .contains_key(header::AUTHORIZATION)
    );
    assert!(calls.try_recv().is_err());
}

async fn unsupported(route: MethodRouter) {
    let url = fixture(route).await;
    let feed = Feed::new();
    let failure = timeout(WAIT, playback(&url, &feed)).await.unwrap();
    assert_eq!(failure, Failure::Unsupported);
    assert!(!feed.showing());
    assert!(feed.still().is_none());
}

#[tokio::test]
async fn requires_an_unambiguous_jpeg_media_type_even_for_valid_pixels() {
    for kind in [
        "text/html",
        "multipart/x-mixed-replace",
        "image/png",
        "image/jpeg2000",
    ] {
        unsupported(get(move || async move {
            ([(header::CONTENT_TYPE, kind)], jpeg(1, 1))
        }))
        .await;
    }
    unsupported(get(|| async {
        let mut response = jpeg(1, 1).into_response();
        response.headers_mut().remove(header::CONTENT_TYPE);
        response
    }))
    .await;
    unsupported(get(|| async {
        axum::response::Response::builder()
            .header(header::CONTENT_TYPE, "image/jpeg")
            .header(header::CONTENT_TYPE, "text/html")
            .body(Body::from(jpeg(1, 1)))
            .unwrap()
    }))
    .await;
}

#[tokio::test]
async fn rejects_damaged_truncated_or_oversized_pixels() {
    let mut truncated = jpeg(2, 3);
    truncated.pop();
    for body in [
        b"not a photo".to_vec(),
        b"\xff\xd8broken\xff\xd9".to_vec(),
        truncated,
        jpeg(MAX_SIDE + 1, 1),
        jpeg(1, MAX_SIDE + 1),
    ] {
        unsupported(get(move || async move {
            ([(header::CONTENT_TYPE, "image/jpeg")], body)
        }))
        .await;
    }
}

#[tokio::test]
async fn bounds_advertised_and_chunked_bodies() {
    unsupported(get(|| async {
        axum::response::Response::builder()
            .header(header::CONTENT_TYPE, "image/jpeg")
            .header(header::CONTENT_LENGTH, MAX_BYTES + 1)
            .body(Body::from_stream(futures::stream::pending::<
                Result<Bytes, Infallible>,
            >()))
            .unwrap()
    }))
    .await;
    unsupported(get(|| async {
        let chunk = Bytes::from(vec![0; 256 * 1024]);
        let chunks = futures::stream::repeat(Ok::<_, Infallible>(chunk))
            .take(33)
            .chain(futures::stream::pending());
        (
            [(header::CONTENT_TYPE, "image/jpeg")],
            Body::from_stream(chunks),
        )
    }))
    .await;
}

#[tokio::test]
async fn the_deadline_covers_the_whole_body_not_just_the_headers() {
    let (tx, mut started) = mpsc::unbounded_channel();
    let url = fixture(get(move || {
        tx.send(()).unwrap();
        async {
            let body = Body::from_stream(futures::stream::pending::<Result<Bytes, Infallible>>());
            ([(header::CONTENT_TYPE, "image/jpeg")], body)
        }
    }))
    .await;
    let feed = Feed::new();
    let relay = playback(&url, &feed);
    tokio::pin!(relay);
    tokio::select! {
        failure = &mut relay => panic!("relay stopped: {failure:?}"),
        _ = started.recv() => {}
    }
    tokio::time::pause();
    tokio::time::advance(WAIT).await;
    assert_eq!(timeout(PERIOD, relay).await.unwrap(), Failure::Unreachable);
    assert!(!feed.showing());
}
