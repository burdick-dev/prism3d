//! Printer cameras, watched through Prism3D. The RTSP camera here is a fake that asks for Basic
//! sign-in and sends a real H.264 clip as interleaved RTP. The shared clip is ten frames of
//! ffmpeg's test pattern, 64 by 48, baseline profile, a key frame every five, with SPS and PPS.

#[path = "common/mod.rs"]
mod anonymous;
#[path = "camera/bambu_identity.rs"]
mod bambu_identity;
#[path = "camera/diagnostics.rs"]
mod diagnostics;
#[path = "camera/external.rs"]
mod external;
#[path = "camera/frame_rate.rs"]
mod frame_rate;
use anonymous::equipment as common;
#[path = "camera/h264.rs"]
mod h264;
#[path = "camera/overlay_access.rs"]
mod overlay_access;
#[path = "camera/overlay_tokens.rs"]
mod overlay_tokens;
#[path = "camera/plate_check.rs"]
mod plate_check;
#[path = "common/plate_scene.rs"]
mod plate_scene;
#[path = "camera/rotation.rs"]
mod rotation;
#[path = "camera/timelapse_edits.rs"]
mod timelapse_edits;
#[path = "camera/timelapse_library.rs"]
mod timelapse_library;
#[path = "camera/timelapses.rs"]
mod timelapses;
#[path = "camera/usb.rs"]
mod usb;

use std::sync::Arc;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use common::App;
use futures::StreamExt;
use h264::{frames, packets, reply, sdp};
use serde_json::Value;
use serde_json::json;
use tokio::io::AsyncBufReadExt;
use tokio::io::AsyncReadExt;
use tokio::io::AsyncWriteExt;
use tokio::io::BufReader;
use tokio::net::TcpListener;
use tokio::net::TcpStream;
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use uuid::Uuid;

const SIGN_IN: &str = "maker:s3cret";
/// What a browser's MediaSource is told the clip is: `avc1.` and then the profile, constraint
/// and level bytes of the fixture's SPS, which are `42 c0 0a`.
const CODEC: &str = "avc1.42C00A";
/// A Bambu printer's LAN access code, and how its camera is signed in to with it.
const ACCESS_CODE: &str = "1234abcd";
const BAMBU_SIGN_IN: &str = "bblp:1234abcd";
const SERIAL: &str = "0938AC5B0600334";

/// With the SQLite writer reserved by the fixture, wait for the request to reach its write fence.
/// Middleware only reads the credential; the handler holds it through the Machines transaction.
async fn wait_for_admin_write(host: &sqlx::PgPool) {
    loop {
        let result: Result<Uuid, _> = sqlx::query_scalar(
            "select s.link_id from profile_sign_ins s join profiles p on p.id = s.profile_id
             where p.workshop_role = 'admin' for update of s nowait",
        )
        .fetch_one(host)
        .await;
        match result {
            Err(sqlx::Error::Database(error)) if error.code().as_deref() == Some("55P03") => return,
            other => {
                other.expect("probe the fixture Admin credential");
                tokio::task::yield_now().await;
            }
        }
    }
}

/// Counts the connections the fake camera has taken, and those still open.
#[derive(Clone, Default)]
struct Camera {
    taken: Arc<AtomicUsize>,
    open: Arc<AtomicUsize>,
}

struct Open(Arc<AtomicUsize>);

impl Drop for Open {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// A fake RTSP camera on a free port, and its `host:port`.
async fn rtsp_camera() -> (String, Camera) {
    camera_sending(Order::Shown).await
}

/// The order the fake camera stamps its frames in.
#[derive(Clone, Copy)]
enum Order {
    /// Each frame is shown after the one before it.
    Shown,
    /// The second and third frame of each five swap times, as B-frames do.
    Reordered,
}

async fn camera_sending(order: Order) -> (String, Camera) {
    camera_serving(order, None).await
}

/// A fake Bambu RTSP camera with a certificate for the saved printer.
async fn camera_over_tls() -> (String, Camera) {
    camera_serving(Order::Shown, Some(bambu_tls())).await
}

fn bambu_tls() -> tokio_rustls::TlsAcceptor {
    tls_acceptor(test_support::bambu_ca().issue(SERIAL), &[])
}

fn tls_acceptor(
    certificate: rcgen::CertifiedKey<rcgen::KeyPair>,
    intermediates: &[Vec<u8>],
) -> tokio_rustls::TlsAcceptor {
    let chain = std::iter::once(certificate.cert.der().clone())
        .chain(intermediates.iter().cloned().map(Into::into))
        .collect();
    let key =
        rustls::pki_types::PrivateKeyDer::Pkcs8(certificate.signing_key.serialize_der().into());
    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = rustls::ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(chain, key)
        .unwrap();
    tokio_rustls::TlsAcceptor::from(Arc::new(config))
}

async fn camera_serving(order: Order, tls: Option<tokio_rustls::TlsAcceptor>) -> (String, Camera) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let camera = Camera::default();
    let counting = camera.clone();
    let base = address.clone();
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            counting.taken.fetch_add(1, Ordering::SeqCst);
            counting.open.fetch_add(1, Ordering::SeqCst);
            let open = Open(counting.open.clone());
            tokio::spawn(answer(stream, tls.clone(), base.clone(), order, open));
        }
    });
    (address, camera)
}

/// Answers one client, over TLS when the camera has `tls`.
async fn answer(
    stream: TcpStream,
    tls: Option<tokio_rustls::TlsAcceptor>,
    address: String,
    order: Order,
    _open: Open,
) {
    match tls {
        None => connection(stream, address, order, false).await,
        Some(tls) => {
            if let Ok(stream) = tls.accept(stream).await {
                connection(stream, address, order, true).await;
            }
        }
    }
}

struct Request {
    method: String,
    cseq: String,
    signed_in: bool,
    /// The request's address says `rtsps://`.
    secure: bool,
}

/// Reads requests off the connection, skipping any interleaved data the client sends.
async fn requests(reader: impl tokio::io::AsyncRead + Unpin, sender: mpsc::Sender<Request>) {
    let mut reader = BufReader::new(reader);
    let expected =
        [SIGN_IN, BAMBU_SIGN_IN].map(|sign_in| format!("Basic {}", STANDARD.encode(sign_in)));
    loop {
        let Ok(buffer) = reader.fill_buf().await else {
            return;
        };
        if buffer.is_empty() {
            return;
        }
        if buffer[0] == b'$' {
            let mut header = [0; 4];
            reader.read_exact(&mut header).await.unwrap();
            let mut skipped = vec![0; usize::from(u16::from_be_bytes([header[2], header[3]]))];
            reader.read_exact(&mut skipped).await.unwrap();
            continue;
        }
        let mut lines = Vec::new();
        loop {
            let mut line = String::new();
            if reader.read_line(&mut line).await.unwrap_or(0) == 0 {
                return;
            }
            let line = line.trim_end().to_string();
            if line.is_empty() {
                break;
            }
            lines.push(line);
        }
        let header = |name: &str| {
            lines.iter().find_map(|line| {
                let (key, value) = line.split_once(':')?;
                key.eq_ignore_ascii_case(name)
                    .then(|| value.trim().to_string())
            })
        };
        let request = Request {
            method: lines[0].split(' ').next().unwrap().to_string(),
            cseq: header("CSeq").unwrap_or_default(),
            signed_in: header("Authorization").is_some_and(|given| expected.contains(&given)),
            secure: scheme(&lines[0]) == "rtsps",
        };
        if sender.send(request).await.is_err() {
            return;
        }
    }
}

/// The scheme of the address in a request line, which is a method, an address and a version.
fn scheme(request_line: &str) -> String {
    let address = request_line.split(' ').nth(1).unwrap_or_default();
    url::Url::parse(address).map_or_else(|_| String::new(), |url| url.scheme().to_string())
}

/// Answers one client: Basic sign-in for DESCRIBE, then the clip on a loop at ten frames a second.
/// Over TLS, a request whose address says `rtsp://` is redirected, as a Bambu printer does.
async fn connection<S>(stream: S, address: String, order: Order, tls: bool)
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Send + 'static,
{
    let (reader, mut writer) = tokio::io::split(stream);
    let (sender, mut received) = mpsc::channel(8);
    tokio::spawn(requests(reader, sender));
    let frames = frames();
    let session = "Session: 5052;timeout=60".to_string();
    let mut playing = false;
    let mut ticker = tokio::time::interval(Duration::from_millis(100));
    let (mut sequence, mut sent) = (1u16, 0u32);
    loop {
        let out = tokio::select! {
            request = received.recv() => {
                let Some(request) = request else { return };
                let cseq = &request.cseq;
                match request.method.as_str() {
                    _ if tls && !request.secure => reply(cseq, "301 Moved Permanently",
                        &[format!("Location: rtsps://{address}/1")], ""),
                    "DESCRIBE" if !request.signed_in => reply(cseq, "401 Unauthorized",
                        &["WWW-Authenticate: Basic realm=\"camera\"".to_string()], ""),
                    "DESCRIBE" => reply(cseq, "200 OK", &[
                        "Content-Type: application/sdp".to_string(),
                        format!("Content-Base: rtsp://{address}/stream/"),
                    ], &sdp(&frames)),
                    "SETUP" => reply(cseq, "200 OK", &[
                        "Transport: RTP/AVP/TCP;unicast;interleaved=0-1".to_string(),
                        session.clone(),
                    ], ""),
                    "PLAY" => {
                        playing = true;
                        reply(cseq, "200 OK", &[session.clone(),
                            format!("RTP-Info: url=rtsp://{address}/stream/trackID=0;seq=1;rtptime=0")], "")
                    }
                    "TEARDOWN" => {
                        let _ = writer.write_all(&reply(cseq, "200 OK", std::slice::from_ref(&session), "")).await;
                        return;
                    }
                    _ => reply(cseq, "200 OK", &["Public: OPTIONS, DESCRIBE, SETUP, PLAY, TEARDOWN, GET_PARAMETER".to_string()], ""),
                }
            }
            _ = ticker.tick(), if playing => {
                let frame = &frames[sent as usize % frames.len()];
                let shown = match (order, sent % 5) {
                    (Order::Reordered, 1) => sent + 1,
                    (Order::Reordered, 2) => sent - 1,
                    _ => sent,
                };
                let timestamp = shown * 9000;
                sent += 1;
                packets(frame, &mut sequence, timestamp)
            }
        };
        if writer.write_all(&out).await.is_err() {
            return;
        }
    }
}

/// The app with one saved printer whose camera is `camera`.
async fn workshop(db: &common::Database, camera: &str) -> (App, Uuid) {
    // Route only the fixture's fake DNS name to its bound listener. Real
    // loopback URLs are still rejected by the production validation path.
    let mut options = common::Options::default();
    let mut camera = camera.to_owned();
    if let Ok(mut url) = url::Url::parse(&camera)
        && url.host_str() == Some("127.0.0.1")
    {
        let peer = ([127, 0, 0, 1], url.port().unwrap()).into();
        options.cameras = prism3d::Cameras::with_fixture(Duration::from_millis(50), peer);
        url.set_host(Some("camera.invalid")).unwrap();
        camera = url.to_string();
    }
    let app = common::serve_with(db, options).await;
    let id = Uuid::new_v4();
    machines_sql!(
        &db.pool,
        sqlx::query(
            "insert into printers (id, name, protocol, address, status, model)
             values ($1, 'U1', 'moonraker', 'http://127.0.0.1:9', 'connected', 'snapmaker-u1')",
        )
        .bind(id),
        execute
    )
    .unwrap();
    let response = edit(&app, id, json!({ "camera": camera })).await;
    assert_eq!(response.status(), 204);
    (app, id)
}

/// Saves the printer as it is, with `change` on top.
async fn edit(app: &App, id: Uuid, change: Value) -> reqwest::Response {
    let mut body = json!({"name": "U1", "model": "snapmaker-u1", "address": "http://127.0.0.1:9"});
    body.as_object_mut()
        .unwrap()
        .extend(change.as_object().unwrap().clone());
    reqwest::Client::new()
        .post(format!("{}/api/printers/{id}", app.url))
        .json(&body)
        .send()
        .await
        .unwrap()
}

async fn listed(app: &App) -> Value {
    let printers: Value = reqwest::get(format!("{}/api/printers", app.url))
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    printers[0].clone()
}

type Socket = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<TcpStream>>;

async fn watch(app: &App, id: Uuid) -> Socket {
    let url = format!(
        "{}/api/printers/{id}/camera/stream",
        app.url.replace("http", "ws")
    );
    tokio_tungstenite::connect_async(url).await.unwrap().0
}

/// The next message, waiting at most a few seconds.
async fn next(socket: &mut Socket) -> Message {
    tokio::time::timeout(Duration::from_secs(10), socket.next())
        .await
        .expect("a message from the camera")
        .unwrap()
        .unwrap()
}

/// The kind of the first MP4 box in a binary message.
fn first_box(message: &Message) -> String {
    let Message::Binary(bytes) = message else {
        panic!("expected a binary message, got {message:?}");
    };
    String::from_utf8(bytes[4..8].to_vec()).unwrap()
}

/// Whether a text message is the stream's error, `{"error": code}`, and not its codec.
fn is_error(text: &str) -> bool {
    serde_json::from_str::<Value>(text).is_ok_and(|message| message.get("error").is_some())
}

/// The first error the stream sends, after whatever came before it.
async fn first_error(socket: &mut Socket) -> String {
    loop {
        if let Message::Text(text) = next(socket).await
            && is_error(&text)
        {
            return text.to_string();
        }
    }
}

/// `work`, which must finish within `limit`.
async fn within<T>(limit: Duration, work: impl std::future::Future<Output = T>) -> T {
    tokio::time::timeout(limit, work)
        .await
        .expect("finished in time")
}

async fn until(ready: impl Fn() -> bool) {
    for _ in 0..100 {
        if ready() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("the condition did not hold in time");
}

#[tokio::test]
async fn the_card_sees_the_camera_kind_and_address_but_never_its_password() {
    let db = common::database().await;
    let (app, id) = workshop(&db, "rtsp://maker:s3cret@192.168.1.20:554/stream1?key=abc").await;
    let mut printer = listed(&app).await;
    let revision = printer["camera"]
        .as_object_mut()
        .unwrap()
        .remove("revision")
        .unwrap();
    assert!(revision.as_str().unwrap().parse::<Uuid>().is_ok());
    assert_eq!(
        printer["camera"],
        json!({"kind": "rtsp", "shown": "rtsp://192.168.1.20:554/stream1"})
    );
    assert!(!printer.to_string().contains("s3cret")); // allow-text-assert: proves the camera's password is absent from the listing

    // Left empty, the camera is kept; forgotten, it is gone.
    assert_eq!(edit(&app, id, json!({"camera": ""})).await.status(), 204);
    assert_eq!(listed(&app).await["camera"]["kind"], "rtsp");
    assert_eq!(
        edit(&app, id, json!({"forget_camera": true}))
            .await
            .status(),
        204
    );
    assert_eq!(listed(&app).await["camera"], Value::Null);
    assert_eq!(snapshot(&app, id).await.status(), 404);
}

#[tokio::test]
async fn a_camera_address_prism3d_cannot_open_is_refused() {
    let db = common::database().await;
    let (app, id) = workshop(&db, "http://u1.local/webcam/?action=stream").await;
    let refused = edit(&app, id, json!({"camera": "ftp://u1.local/webcam"})).await;
    assert_eq!(refused.status(), 422);
    let body: Value = refused.json().await.unwrap();
    assert_eq!(body["error"], "camera");
    assert_eq!(listed(&app).await["camera"]["kind"], "mjpeg");
}

#[tokio::test]
async fn an_rtsp_camera_arrives_as_its_codec_an_init_segment_and_then_fragments() {
    let db = common::database().await;
    let (camera, _) = rtsp_camera().await;
    let (app, id) = workshop(&db, &format!("rtsp://{SIGN_IN}@{camera}/stream")).await;
    let mut socket = watch(&app, id).await;
    let Message::Text(codec) = next(&mut socket).await else {
        panic!("the codec comes first");
    };
    let codec: Value = serde_json::from_str(&codec).unwrap();
    assert_eq!(codec, json!({"codec": CODEC, "width": 64, "height": 48}));
    assert_eq!(first_box(&next(&mut socket).await), "ftyp");
    assert_eq!(first_box(&next(&mut socket).await), "moof");
    assert_eq!(first_box(&next(&mut socket).await), "moof");
}

#[tokio::test]
async fn people_watching_one_camera_share_one_connection_to_it_which_closes_after_they_go() {
    let db = common::database().await;
    let (address, camera) = rtsp_camera().await;
    let (app, id) = workshop(&db, &format!("rtsp://{SIGN_IN}@{address}/stream")).await;
    let mut first = watch(&app, id).await;
    let mut second = watch(&app, id).await;
    for socket in [&mut first, &mut second] {
        assert!(matches!(next(socket).await, Message::Text(_)));
        assert_eq!(first_box(&next(socket).await), "ftyp");
        assert_eq!(first_box(&next(socket).await), "moof");
    }
    // retina's DESCRIBE is answered 401 first, on the same connection.
    assert_eq!(camera.taken.load(Ordering::SeqCst), 1);
    first.close(None).await.unwrap();
    second.close(None).await.unwrap();
    until(|| camera.open.load(Ordering::SeqCst) == 0).await;
}

#[tokio::test]
async fn a_camera_that_sends_b_frames_is_not_shown_yet() {
    let db = common::database().await;
    let (address, _) = camera_sending(Order::Reordered).await;
    let (app, id) = workshop(&db, &format!("rtsp://{SIGN_IN}@{address}/stream")).await;
    let mut socket = watch(&app, id).await;
    let refusal = within(Duration::from_secs(10), first_error(&mut socket)).await;
    assert_eq!(refusal, r#"{"error":"unsupported"}"#);
}

#[tokio::test]
async fn a_camera_that_does_not_answer_says_it_could_not_be_reached() {
    let db = common::database().await;
    let unused = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = unused.local_addr().unwrap();
    drop(unused);
    let (app, id) = workshop(&db, &format!("rtsp://{address}/stream")).await;
    let mut socket = watch(&app, id).await;
    assert_eq!(
        next(&mut socket).await,
        Message::Text(r#"{"error":"unreachable"}"#.into())
    );
}

#[tokio::test]
async fn another_site_cannot_open_the_camera_stream() {
    let db = common::database().await;
    let (app, id) = workshop(&db, "rtsp://192.168.1.20/stream").await;
    let url = format!(
        "{}/api/printers/{id}/camera/stream",
        app.url.replace("http", "ws")
    );
    let mut request = url.into_client_request().unwrap();
    request
        .headers_mut()
        .insert("origin", "http://elsewhere.example".parse().unwrap());
    let refused = tokio_tungstenite::connect_async(request).await.unwrap_err();
    let tokio_tungstenite::tungstenite::Error::Http(response) = refused else {
        panic!("expected an HTTP refusal, got {refused}");
    };
    assert_eq!(response.status(), 403);
}

/// A fake MJPEG camera that wants Basic sign-in and sends two frames over and over.
/// An MJPEG stream that wants Basic sign-in and sends two frames over and over.
async fn mjpeg_stream(headers: axum::http::HeaderMap) -> axum::response::Response {
    use axum::response::IntoResponse;
    let expected = format!("Basic {}", STANDARD.encode(SIGN_IN));
    if headers
        .get("authorization")
        .and_then(|value| value.to_str().ok())
        != Some(&expected)
    {
        return axum::http::StatusCode::UNAUTHORIZED.into_response();
    }
    let parts = futures::stream::iter(0..).then(|index: u32| async move {
        tokio::time::sleep(Duration::from_millis(50)).await;
        let jpeg = format!("\u{FF}\u{D8}frame {}\u{FF}\u{D9}", index % 2);
        let jpeg: Vec<u8> = jpeg.chars().map(|c| c as u8).collect();
        let mut part = b"--cam\r\nContent-Type: image/jpeg\r\n\r\n".to_vec();
        part.extend_from_slice(&jpeg);
        part.extend_from_slice(b"\r\n");
        Ok::<_, std::convert::Infallible>(part)
    });
    axum::response::Response::builder()
        .header("content-type", "multipart/x-mixed-replace; boundary=cam")
        .body(axum::body::Body::from_stream(parts))
        .unwrap()
}

/// A fake MJPEG camera at `/stream`.
async fn mjpeg_camera() -> String {
    common::serve_fake(axum::Router::new().route("/stream", axum::routing::get(mjpeg_stream))).await
}

/// A web page at `/webcam/webrtc`, as camera-streamer and v4l2-mpp serve, with their MJPEG stream
/// beside it at `/webcam/stream.mjpg` when `with_stream`.
async fn camera_page(with_stream: bool) -> String {
    let page = || async { axum::response::Html("<!doctype html><title>WebRTC</title>") };
    let mut router = axum::Router::new().route("/webcam/webrtc", axum::routing::get(page));
    if with_stream {
        router = router.route("/webcam/stream.mjpg", axum::routing::get(mjpeg_stream));
    }
    common::serve_fake(router).await
}

/// The MJPEG route's answer, and once it has failed, why.
async fn image(app: &App, id: Uuid) -> (u16, Value) {
    let response = reqwest::get(format!("{}/api/printers/{id}/camera/mjpeg", app.url))
        .await
        .unwrap();
    let status = response.status().as_u16();
    drop(response);
    (status, camera_failure(app, id).await)
}

async fn camera_failure(app: &App, id: Uuid) -> Value {
    let response = reqwest::get(format!("{}/api/printers/{id}/camera/failure", app.url))
        .await
        .unwrap();
    match response.status().as_u16() {
        204 => Value::Null,
        200 => response.json().await.unwrap(),
        other => panic!("unexpected camera failure status {other}"),
    }
}

#[tokio::test]
async fn an_mjpeg_camera_is_passed_on_as_mjpeg() {
    let db = common::database().await;
    let camera = mjpeg_camera().await;
    let (app, id) = workshop(&db, &format!("http://{SIGN_IN}@{camera}/stream")).await;
    let response = reqwest::get(format!("{}/api/printers/{id}/camera/mjpeg", app.url))
        .await
        .unwrap();
    assert_eq!(response.status(), 200);
    assert_eq!(
        response.headers()["content-type"],
        "multipart/x-mixed-replace; boundary=prism3d"
    );
    let mut body = response.bytes_stream();
    let mut seen = Vec::new();
    within(Duration::from_secs(10), async {
        while !seen.windows(9).any(|window| window == b"frame 1\xFF\xD9") {
            seen.extend_from_slice(&body.next().await.unwrap().unwrap());
        }
    })
    .await;
    assert!(seen.starts_with(b"--prism3d\r\nContent-Type: image/jpeg\r\nContent-Length: "));
}

#[tokio::test]
async fn an_mjpeg_camera_that_cannot_be_reached_fails_the_image() {
    let db = common::database().await;
    let unused = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = unused.local_addr().unwrap();
    drop(unused);
    let (app, id) = workshop(&db, &format!("http://{address}/stream")).await;
    assert_eq!(
        image(&app, id).await,
        (502, json!({"error": "unreachable"}))
    );
}

#[tokio::test]
async fn a_camera_page_leads_to_the_mjpeg_stream_beside_it() {
    let db = common::database().await;
    let camera = camera_page(true).await;
    let (app, id) = workshop(&db, &format!("http://{SIGN_IN}@{camera}/webcam/webrtc")).await;
    assert_eq!(image(&app, id).await, (200, Value::Null));
}

#[tokio::test]
async fn a_web_page_with_no_stream_beside_it_is_named_as_a_page() {
    let db = common::database().await;
    let camera = camera_page(false).await;
    let (app, id) = workshop(&db, &format!("http://{camera}/webcam/webrtc")).await;
    assert_eq!(image(&app, id).await, (502, json!({"error": "page"})));
}

#[tokio::test]
async fn the_camera_needs_a_session_once_sign_in_is_required() {
    let db = common::database().await;
    let (_admin, id) = workshop(&db, "http://u1.local/webcam/?action=stream").await;
    let app = anonymous::serve(&db).await;
    sqlx::query("update sign_in_policy set required = true")
        .execute(&db.host_pool)
        .await
        .unwrap();
    let response = reqwest::get(format!("{}/api/printers/{id}/camera/mjpeg", app.url))
        .await
        .unwrap();
    assert_eq!(response.status(), 401);
    let refused = tokio_tungstenite::connect_async(format!(
        "{}/api/printers/{id}/camera/stream",
        app.url.replace("http", "ws")
    ))
    .await
    .unwrap_err();
    assert!(
        matches!(refused, tokio_tungstenite::tungstenite::Error::Http(ref r) if r.status() == 401)
    );
}

/// A fake RTSP camera at `host:port` that offers only audio.
async fn audio_camera() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap().to_string();
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            tokio::spawn(audio_connection(stream));
        }
    });
    address
}

/// Answers one client of the audio-only camera.
async fn audio_connection(stream: TcpStream) {
    let sdp = "v=0\r\no=- 0 0 IN IP4 127.0.0.1\r\ns=Prism3D test camera\r\nt=0 0\r\n\
               m=audio 0 RTP/AVP 0\r\na=rtpmap:0 PCMU/8000\r\na=control:trackID=0\r\n";
    let (reader, mut writer) = stream.into_split();
    let (sender, mut received) = mpsc::channel(8);
    tokio::spawn(requests(reader, sender));
    while let Some(request) = received.recv().await {
        let out = match request.method.as_str() {
            "DESCRIBE" => reply(
                &request.cseq,
                "200 OK",
                &["Content-Type: application/sdp".to_string()],
                sdp,
            ),
            _ => reply(
                &request.cseq,
                "200 OK",
                &["Public: OPTIONS, DESCRIBE".to_string()],
                "",
            ),
        };
        if writer.write_all(&out).await.is_err() {
            return;
        }
    }
}

#[tokio::test]
async fn a_camera_with_no_h264_video_is_not_shown_yet() {
    let db = common::database().await;
    let address = audio_camera().await;
    let (app, id) = workshop(&db, &format!("rtsp://{address}/stream")).await;
    let mut socket = watch(&app, id).await;
    let refusal = within(Duration::from_secs(10), first_error(&mut socket)).await;
    assert_eq!(refusal, r#"{"error":"unsupported"}"#);
}

#[tokio::test]
async fn an_address_that_gives_a_single_picture_is_not_a_stream_prism3d_shows() {
    let db = common::database().await;
    let picture = || async {
        (
            [("content-type", "image/jpeg")],
            b"\xFF\xD8still\xFF\xD9".to_vec(),
        )
    };
    // A neutral path selects MJPEG, not a recognized snapshot endpoint.
    let camera =
        common::serve_fake(axum::Router::new().route("/picture", axum::routing::get(picture)))
            .await;
    let (app, id) = workshop(&db, &format!("http://{camera}/picture")).await;
    assert_eq!(
        image(&app, id).await,
        (502, json!({"error": "unsupported"}))
    );
}

/// Everything this test binary logs. One subscriber for the whole binary, because tracing caches
/// whether a log line is wanted across threads, which a subscriber held by one test can miss.
/// What the tests' subscriber saw: the formatted lines, and each event as its level and fields.
#[derive(Clone, Default)]
struct Log(Arc<std::sync::Mutex<Vec<u8>>>, Events);

/// One logged event. A field holds what the log would print for it.
#[derive(Clone)]
struct Event {
    level: tracing::Level,
    fields: std::collections::BTreeMap<&'static str, String>,
}

#[derive(Clone, Default)]
struct Events(Arc<std::sync::Mutex<Vec<Event>>>);

impl Log {
    fn events(&self) -> Vec<Event> {
        self.1.0.lock().unwrap().clone()
    }
}

impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for Events {
    fn on_event(
        &self,
        event: &tracing::Event<'_>,
        _context: tracing_subscriber::layer::Context<'_, S>,
    ) {
        let mut fields = Fields::default();
        event.record(&mut fields);
        self.0.lock().unwrap().push(Event {
            level: *event.metadata().level(),
            fields: fields.0,
        });
    }
}

#[derive(Default)]
struct Fields(std::collections::BTreeMap<&'static str, String>);

impl tracing::field::Visit for Fields {
    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        self.0.insert(field.name(), format!("{value:?}"));
    }

    fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
        self.0.insert(field.name(), value.to_string());
    }
}

impl std::io::Write for Log {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn camera_log() -> &'static Log {
    use tracing_subscriber::prelude::*;
    static LOG: std::sync::OnceLock<Log> = std::sync::OnceLock::new();
    LOG.get_or_init(|| {
        let log = Log::default();
        let writer = log.clone();
        tracing_subscriber::registry()
            .with(tracing_subscriber::filter::filter_fn(
                prism3d::safe_log_target,
            ))
            .with(
                tracing_subscriber::fmt::layer()
                    .with_writer(move || writer.clone())
                    .with_ansi(false),
            )
            .with(log.1.clone())
            .init();
        log
    })
}

#[tokio::test]
async fn a_failed_camera_is_logged_with_why_but_not_its_password() {
    let log = camera_log();
    let db = common::database().await;
    let camera = camera_page(false).await;
    let (app, id) = workshop(
        &db,
        &format!("http://{SIGN_IN}@{camera}/webcam/webrtc?token=hidden"),
    )
    .await;
    // Another fake may have used this port before we bound it. Only read new warnings.
    let start = log.events().len();
    assert_eq!(image(&app, id).await.1, json!({"error": "page"}));
    let shown = format!(
        "http://camera.invalid:{}/webcam/webrtc",
        camera.split_once(':').unwrap().1
    );
    let events = log.events();
    let event = events[start..]
        .iter()
        .find(|event| event.fields.get("camera") == Some(&shown))
        .expect("the failure is logged with the camera's address");
    assert_eq!(event.level, tracing::Level::WARN);
    assert_eq!(event.fields["failure"], "page");
    assert_eq!(
        event.fields.keys().copied().collect::<Vec<_>>(),
        ["camera", "detail", "failure", "message"]
    );
    for said in event.fields.values() {
        let secret = ["s3cret", "maker", "hidden"]
            .into_iter()
            .find(|secret| said.contains(secret)); // allow-text-assert: proves the camera's secrets are absent from the logged event
        assert_eq!(secret, None, "{said}");
    }
}

/// The app with one Bambu printer of `model`, whose camera it reaches on `camera_port`.
async fn bambu_printer(db: &common::Database, model: &str, camera_port: u16) -> (App, Uuid) {
    let options = common::Options {
        cameras: prism3d::Cameras::with_bambu_port(Duration::from_millis(50), camera_port),
        ..common::Options::default()
    };
    let app = common::serve_with(db, options).await;
    let id = Uuid::new_v4();
    machines_sql!(
        &db.pool,
        sqlx::query(
            "insert into printers (id, name, protocol, address, access_token, status, model, access_user, serial)
             values ($1, 'H3C', 'bambu', '127.0.0.1:9', $2, 'connected', $3, 'bblp', $4)",
        )
        .bind(id)
        .bind(ACCESS_CODE)
        .bind(model)
        .bind(SERIAL),
        execute
    )
    .unwrap();
    (app, id)
}

#[tokio::test]
async fn a_bambu_printer_is_watched_through_its_own_camera_over_tls() {
    let db = common::database().await;
    let (camera, _) = camera_over_tls().await;
    let port = camera.rsplit_once(':').unwrap().1.parse().unwrap();
    let (app, id) = bambu_printer(&db, "bambu-h3c", port).await;
    assert_eq!(
        listed(&app).await["camera"],
        json!({"kind": "rtsp", "shown": "rtsps://127.0.0.1:322/streaming/live/1"})
    );
    let mut socket = watch(&app, id).await;
    let Message::Text(codec) = next(&mut socket).await else {
        panic!("the codec comes first");
    };
    let codec: Value = serde_json::from_str(&codec).unwrap();
    assert_eq!(codec, json!({"codec": CODEC, "width": 64, "height": 48}));
    assert_eq!(first_box(&next(&mut socket).await), "ftyp");
    assert_eq!(first_box(&next(&mut socket).await), "moof");
}

#[tokio::test]
async fn a_bambu_camera_that_turns_prism3d_away_asks_for_liveview() {
    let db = common::database().await;
    let unused = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = unused.local_addr().unwrap().port();
    drop(unused);
    let (app, id) = bambu_printer(&db, "bambu-x1c", port).await;
    let mut socket = watch(&app, id).await;
    let refusal = within(Duration::from_secs(10), first_error(&mut socket)).await;
    assert_eq!(refusal, r#"{"error":"liveview"}"#);
}

/// A fake A1 or P1 camera, as `host:port`: TLS, an 80-byte sign-in that must carry `bblp` and
/// `access_code`, then a JPEG frame every 50 ms, each after a 16-byte header giving its length.
async fn chamber_camera(access_code: &'static str) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let tls = bambu_tls();
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            tokio::spawn(chamber_connection(tls.clone(), stream, access_code));
        }
    });
    address
}

async fn chamber_connection(tls: tokio_rustls::TlsAcceptor, stream: TcpStream, access_code: &str) {
    let Ok(stream) = tls.accept(stream).await else {
        return;
    };
    chamber_frames(stream, access_code).await;
}

async fn chamber_frames(
    mut stream: impl tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
    access_code: &str,
) {
    let mut sign_in = [0; 80];
    if stream.read_exact(&mut sign_in).await.is_err() {
        return;
    }
    let mut expected = [0; 80];
    expected[0] = 0x40;
    expected[5] = 0x30;
    expected[16..20].copy_from_slice(b"bblp");
    expected[48..48 + access_code.len()].copy_from_slice(access_code.as_bytes());
    if sign_in != expected {
        return;
    }
    for index in 0u32.. {
        let jpeg = [
            b"\xFF\xD8chamber ".as_slice(),
            (index % 2).to_string().as_bytes(),
            b"\xFF\xD9",
        ]
        .concat();
        let mut frame = u32::try_from(jpeg.len()).unwrap().to_le_bytes().to_vec();
        frame.extend_from_slice(&[0; 12]);
        frame.extend_from_slice(&jpeg);
        if stream.write_all(&frame).await.is_err() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

#[tokio::test]
async fn an_a1_is_watched_through_its_cameras_jpeg_frames_as_mjpeg() {
    let db = common::database().await;
    let camera = chamber_camera(ACCESS_CODE).await;
    let port = camera.rsplit_once(':').unwrap().1.parse().unwrap();
    let (app, id) = bambu_printer(&db, "bambu-a1", port).await;
    assert_eq!(
        listed(&app).await["camera"],
        json!({"kind": "mjpeg", "shown": "bambu-chamber://127.0.0.1:6000/"})
    );
    let response = reqwest::get(format!("{}/api/printers/{id}/camera/mjpeg", app.url))
        .await
        .unwrap();
    assert_eq!(response.status(), 200);
    let mut body = response.bytes_stream();
    let mut seen = Vec::new();
    within(Duration::from_secs(10), async {
        while !seen
            .windows(11)
            .any(|window| window == b"chamber 1\xFF\xD9")
        {
            seen.extend_from_slice(&body.next().await.unwrap().unwrap());
        }
    })
    .await;
    assert!(seen.starts_with(b"--prism3d\r\nContent-Type: image/jpeg\r\n"));
}

#[tokio::test]
async fn a_p1_camera_that_turns_prism3d_away_asks_for_liveview() {
    let db = common::database().await;
    let unused = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = unused.local_addr().unwrap().port();
    drop(unused);
    let (app, id) = bambu_printer(&db, "bambu-p1s", port).await;
    assert_eq!(image(&app, id).await, (502, json!({"error": "liveview"})));
}

#[tokio::test]
async fn an_a1_camera_that_refuses_the_access_code_could_not_be_reached() {
    let db = common::database().await;
    let camera = chamber_camera("87654321").await;
    let port = camera.rsplit_once(':').unwrap().1.parse().unwrap();
    let (app, id) = bambu_printer(&db, "bambu-a1-mini", port).await;
    assert_eq!(
        image(&app, id).await,
        (502, json!({"error": "unreachable"}))
    );
}

async fn snapshot(app: &App, id: Uuid) -> reqwest::Response {
    reqwest::get(format!("{}/api/printers/{id}/camera/snapshot", app.url))
        .await
        .unwrap()
}

#[tokio::test]
async fn an_rtsp_cameras_snapshot_is_its_newest_key_frame_as_a_jpeg_of_its_size() {
    let db = common::database().await;
    let (address, camera) = rtsp_camera().await;
    let (app, id) = workshop(&db, &format!("rtsp://{SIGN_IN}@{address}/stream")).await;
    let response = snapshot(&app, id).await;
    assert_eq!(response.status(), 200);
    assert_eq!(response.headers()["content-type"], "image/jpeg");
    assert_eq!(response.headers()["cache-control"], "no-store");
    let jpeg = response.bytes().await.unwrap();
    assert!(jpeg.starts_with(b"\xff\xd8\xff"));
    let at = jpeg
        .windows(2)
        .position(|pair| pair == b"\xff\xc0")
        .unwrap();
    assert_eq!(&jpeg[at + 5..at + 9], &[0, 48, 0, 64], "48 high, 64 wide");
    // The camera was opened for the snapshot only, and closes again after its linger.
    until(|| camera.open.load(Ordering::SeqCst) == 0).await;
}

#[tokio::test]
async fn an_mjpeg_cameras_snapshot_is_a_frame_as_it_sent_it() {
    let db = common::database().await;
    let camera = mjpeg_camera().await;
    let (app, id) = workshop(&db, &format!("http://{SIGN_IN}@{camera}/stream")).await;
    let response = snapshot(&app, id).await;
    assert_eq!(response.status(), 200);
    let jpeg = response.bytes().await.unwrap();
    assert!(
        [
            &b"\xff\xd8frame 0\xff\xd9"[..],
            &b"\xff\xd8frame 1\xff\xd9"[..]
        ]
        .contains(&&jpeg[..]),
        "{jpeg:?}"
    );
}

#[tokio::test]
async fn a_camera_that_cannot_give_a_snapshot_says_why() {
    let db = common::database().await;
    let unused = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = unused.local_addr().unwrap();
    drop(unused);
    let (app, id) = workshop(&db, &format!("rtsp://{address}/stream")).await;
    let response = snapshot(&app, id).await;
    assert_eq!(response.status(), 502);
    assert_eq!(
        response.json::<Value>().await.unwrap(),
        json!({"error": "unreachable"})
    );
}

#[tokio::test]
async fn a_manually_entered_rtsps_camera_reports_an_unsupported_snapshot() {
    let db = common::database().await;
    let (app, id) = workshop(&db, "rtsps://127.0.0.1:9/stream").await;
    let response = snapshot(&app, id).await;
    assert_eq!(response.status(), 502);
    assert_eq!(
        response.json::<Value>().await.unwrap(),
        json!({"error": "unsupported"})
    );
}

#[tokio::test]
async fn an_a1s_snapshot_is_its_cameras_jpeg_frame_and_a_p1_without_liveview_says_so() {
    let db = common::database().await;
    let camera = chamber_camera(ACCESS_CODE).await;
    let port = camera.rsplit_once(':').unwrap().1.parse().unwrap();
    let (app, id) = bambu_printer(&db, "bambu-a1", port).await;
    let jpeg = snapshot(&app, id).await.bytes().await.unwrap();
    assert!(jpeg.starts_with(b"\xff\xd8") && jpeg.windows(7).any(|w| w == b"chamber"));

    let unused = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = unused.local_addr().unwrap().port();
    drop(unused);
    let (app, id) = bambu_printer(&db, "bambu-p1s", port).await;
    let response = snapshot(&app, id).await;
    assert_eq!(response.status(), 502);
    assert_eq!(
        response.json::<Value>().await.unwrap(),
        json!({"error": "liveview"})
    );
}
