//! Native playback through the workshop API, with only the printer and camera faked.
use super::*;
use axum::{Json, http::StatusCode, response::Response, routing::post};
use futures::{SinkExt, StreamExt};
use tokio::sync::{mpsc, oneshot};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async, tungstenite::Message};

#[path = "webrtc/peer.rs"]
mod peer;

type Post = (String, oneshot::Sender<Response>);
type Socket = WebSocketStream<MaybeTlsStream<tokio::net::TcpStream>>;
/// What a browser's MediaSource is told the clip is: `avc1.` and then the profile, constraint
/// and level bytes of the SPS in `fixtures/camera.h264`, which are `42 c0 0a`.
const CODEC: &str = "avc1.42C00A";
const SESSION: &str = "/cam/whep/33517dd8-338a-43ca-9d88-48c65b875c85";

#[tokio::test]
async fn camera_streamer_offers_native_video_before_the_u1_mjpeg_fallback() {
    playback("webrtc-camerastreamer", "/webcam/webrtc", false).await;
}

#[tokio::test]
async fn early_streamer_offer_can_finish_ice_from_the_printer() {
    playback("webrtc-camerastreamer", "/webcam/webrtc", true).await;
}

#[tokio::test]
async fn mediamtx_answers_a_whep_offer_without_an_mjpeg_alias() {
    playback("webrtc-mediamtx", "/cam/whep", false).await;
}

#[tokio::test]
async fn go2rtc_whep_plays_without_a_session_location() {
    playback("webrtc-go2rtc", "/api/webrtc?src=front", false).await;
}

fn router(
    service: &str,
    path: &str,
    send: mpsc::Sender<Post>,
    closed: Arc<tokio::sync::Notify>,
) -> axum::Router {
    let streamer = service == "webrtc-camerastreamer";
    let entry = json!({"uid":"cam", "name":"Chamber", "enabled":true,
        "service":service, "stream_url":path});
    moonraker_router(printer_fixture(true))
        .route(
            SESSION,
            axum::routing::delete(move |headers: HeaderMap| async move {
                assert!(!headers.contains_key("x-api-key"));
                closed.notify_one();
                StatusCode::NO_CONTENT
            }),
        )
        .route(
            "/server/webcams/list",
            get(move || async move { Json(json!({"result":{"webcams":[entry]}})) }),
        )
        .route(
            path.split('?').next().unwrap(),
            post(
                move |uri: Uri, headers: HeaderMap, body: String| async move {
                    if uri.path() == "/api/webrtc" {
                        assert_eq!(uri.query(), Some("src=front"));
                    }
                    assert!(!headers.contains_key("x-api-key"));
                    assert!(!headers.contains_key("authorization"));
                    let mime = if streamer {
                        "application/json"
                    } else {
                        "application/sdp"
                    };
                    assert_eq!(headers["content-type"], mime);
                    let (reply, response) = oneshot::channel();
                    send.send((body, reply)).await.unwrap();
                    response.await.unwrap()
                },
            ),
        )
}

async fn playback(service: &str, path: &str, early: bool) {
    let (_db, app) = common::serve_with_database().await;
    let (send, posts) = mpsc::channel::<Post>(2);
    let released = Arc::new(tokio::sync::Notify::new());
    let (address, socket) = peer::serve(router(service, path, send, released.clone())).await;
    let saved = add_printer(&app, "", &snapmaker(&address.to_string())).await;
    assert_eq!(saved.status(), 201);
    let printer =
        common::listed_when(&app, Duration::from_secs(5), |p| !p["camera"].is_null()).await;
    let camera = &printer["camera"];
    assert_eq!(camera["kind"], "webrtc");
    let alias = (service == "webrtc-camerastreamer").then_some(Value::Bool(true));
    assert_eq!(camera.get("mjpeg_fallback"), alias.as_ref());
    assert!(posts.is_empty(), "discovery must not start signaling");
    let id = printer["id"].as_str().unwrap();
    tokio::select! {
        () = viewers(&app, id, &printer["overlay_revision"]) => {},
        () = camera_session(posts, service, early, socket) => panic!("camera stopped"),
        () = tokio::time::sleep(Duration::from_secs(15)) => panic!("WebRTC playback timed out"),
    }
    if service == "webrtc-mediamtx" {
        tokio::time::timeout(Duration::from_secs(3), released.notified())
            .await
            .expect("last viewer must release the WHEP resource");
    }
}

async fn camera_session(
    mut posts: mpsc::Receiver<Post>,
    service: &str,
    early: bool,
    socket: tokio::net::UdpSocket,
) {
    let streamer = service == "webrtc-camerastreamer";
    let mut camera = peer::Camera::new(streamer, socket);
    let (body, reply) = posts.recv().await.unwrap();
    if streamer {
        let request: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(request["type"], "request");
        assert_eq!(request["iceServers"], json!([]));
        let sdp = camera.offer(early);
        let offer = json!({"type":"offer","id":"cam","sdp":sdp});
        reply.send(Json(offer).into_response()).unwrap();
        let (body, reply) = posts.recv().await.unwrap();
        let answer: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(answer["type"], "answer");
        assert_eq!(answer["id"], "cam");
        camera.accept(answer["sdp"].as_str().unwrap().to_owned());
        reply.send(Json(json!({})).into_response()).unwrap();
    } else {
        let answer = camera.answer(body);
        let headers = [("content-type", "application/sdp")];
        let mut response = (StatusCode::CREATED, headers, answer).into_response();
        if service == "webrtc-mediamtx" {
            response
                .headers_mut()
                .insert("location", SESSION.parse().unwrap());
        }
        reply.send(response).unwrap();
    }
    tokio::select! {
        () = camera.stream() => {},
        _ = posts.recv() => panic!("viewers and snapshots must share one peer"),
    }
}

// The limited viewer receives an independently decodable picture from
// the same WebRTC peer, without renegotiating or using the MJPEG alias.
async fn limited_viewer(url: &str) {
    let (mut limited, _) = connect_async(format!("{url}?fps=2")).await.unwrap();
    check_picture(&mut limited).await;
}

async fn check_picture(limited: &mut Socket) {
    let Message::Binary(frame) = limited.next().await.unwrap().unwrap() else {
        panic!("expected a JPEG from the limited WebRTC viewer");
    };
    let decoded = image::load_from_memory(&frame).unwrap();
    assert_eq!((decoded.width(), decoded.height()), (64, 48));
    limited.close(None).await.unwrap();
}

async fn overlay_viewer(app: &App, id: &str, revision: &Value) {
    let response = common::client()
        .post(format!("{}/api/printers/overlay-tokens", app.url))
        .json(&json!({
            "printer_id": id, "label": "Broadcast", "video": true,
            "fields": [], "lifetime_hours": 1, "revision":revision
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 201);
    let grant: Value = response.json().await.unwrap();
    let token = grant["token"].as_str().unwrap();
    let view: Value = common::client()
        .get(format!("{}/api/overlay", app.url))
        .bearer_auth(token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(view["data"], json!({}));
    let camera = &view["camera"];
    assert_eq!(camera["kind"], "webrtc");
    assert_eq!(camera["orientation"]["rotation"], 0);
    assert!(camera["orientation"].get("revision").is_none());
    assert!(camera.get("shown").is_none());
    let url = format!(
        "{}/api/overlay/stream?fps=2",
        app.url.replacen("http", "ws", 1)
    );
    let (mut socket, _) = connect_async(url).await.unwrap();
    socket.send(Message::Text(token.into())).await.unwrap();
    check_picture(&mut socket).await;
}

async fn viewers(app: &App, id: &str, revision: &Value) {
    let base = format!("{}/api/printers/{id}/camera", app.url);
    let url = format!("{}/stream", base.replacen("http", "ws", 1));
    let mut first = watch(&url).await;
    let mut second = watch(&url).await;
    first.close(None).await.unwrap();
    limited_viewer(&url).await;
    overlay_viewer(app, id, revision).await;
    let response = reqwest::get(format!("{base}/snapshot")).await.unwrap();
    assert_eq!(response.status(), 200);
    assert_eq!(response.headers()["content-type"], "image/jpeg");
    let jpeg = response.bytes().await.unwrap();
    assert!(jpeg.starts_with(b"\xff\xd8\xff") && jpeg.ends_with(b"\xff\xd9"));
    // Both choices should test the actual video, not initiate another negotiation or use the still URL.
    for uid in [None, Some("cam")] {
        let response = common::client()
            .post(format!("{}/api/printers/camera/test", app.url))
            .json(&json!({"source":"discovered","printer_id":id,"uid":uid}))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), 200);
        let report: Value = response.json().await.unwrap();
        assert_eq!(report["kind"], "webrtc");
        assert_eq!(report["width"], 64);
        assert_eq!(report["height"], 48);
    }
    second.close(None).await.unwrap();
}

async fn watch(url: &str) -> Socket {
    let (mut socket, _) = connect_async(url).await.unwrap();
    let header = socket.next().await.unwrap().unwrap().into_text().unwrap();
    let codec: Value = serde_json::from_str(&header).unwrap();
    assert_eq!(codec, json!({"codec": CODEC, "width": 64, "height": 48}));
    for kind in [b"ftyp", b"moof", b"moof"] {
        let message = socket.next().await.unwrap().unwrap();
        let Message::Binary(data) = message else {
            panic!("expected fMP4, got {message:?}");
        };
        assert_eq!(&data[4..8], kind);
    }
    socket
}
