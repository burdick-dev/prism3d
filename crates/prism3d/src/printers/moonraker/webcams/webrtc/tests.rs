use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::{Body, Bytes};
use axum::http::request::Parts;
use axum::response::Response;
use futures::StreamExt;
use tokio::net::TcpListener;
use tokio::sync::mpsc;

use super::*;

const STREAMER: &str = "webrtc-camerastreamer";
const GO: &str = "webrtc-go2rtc";
const MTX: &str = "webrtc-mediamtx";
const REMOTE: &str = concat!(
    "v=0\r\no=- 112 1 IN IP4 127.0.0.1\r\ns=-\r\nt=0 0\r\n",
    "m=video 9 UDP/TLS/RTP/SAVPF 96\r\nc=IN IP4 0.0.0.0\r\n",
    "a=sendonly\r\na=rtpmap:96 H264/90000\r\na=rtcp-mux\r\na=fmtp:96 packetization-mode=1\r\n",
);

fn local() -> String {
    REMOTE.replace("sendonly", "recvonly")
}

fn entry(service: &str, stream: &str) -> Entry {
    serde_json::from_value(json!({
        "uid":"front", "name":"Camera", "enabled":true,
        "service":service, "stream_url":stream
    }))
    .unwrap()
}

fn reply(status: StatusCode, kind: &str, body: impl Into<Body>) -> Response {
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, kind)
        .body(body.into())
        .unwrap()
}

fn json_reply(value: Value) -> Response {
    reply(StatusCode::OK, JSON, value.to_string())
}

fn offer() -> Value {
    json!({"id":"47","type":"offer","sdp":REMOTE})
}

struct Fake {
    printer: Printer,
    requests: mpsc::UnboundedReceiver<(Parts, Bytes)>,
}

impl Fake {
    async fn new(replies: Vec<Response>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let web = Url::parse(&format!("http://{addr}/")).unwrap();
        let printer = Printer::new(web, addr, true).unwrap();
        let (tx, requests) = mpsc::unbounded_channel();
        let replies = Arc::new(Mutex::new(VecDeque::from(replies)));
        let app = Router::new().fallback(move |parts: Parts, body: Bytes| {
            tx.send((parts, body)).unwrap();
            let response = replies.lock().unwrap().pop_front().unwrap_or_default();
            async move { response }
        });
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        Self { printer, requests }
    }

    fn streamer(&self) -> CameraStreamer {
        let camera = entry(STREAMER, "/webcam2/webrtc");
        let endpoint = self.printer.signaling(&camera).unwrap();
        let Signaling::CameraStreamer(streamer) = endpoint.open(self.printer.peer.ip()).unwrap()
        else {
            panic!("wrong signaling");
        };
        streamer
    }

    fn whep(&self, service: &str, path: &str) -> Whep {
        let camera = entry(service, path);
        let endpoint = self.printer.signaling(&camera).unwrap();
        let Signaling::Whep(whep) = endpoint.open(self.printer.peer.ip()).unwrap() else {
            panic!("wrong signaling");
        };
        whep
    }

    fn post(&mut self, path: &str, kind: &str) -> Bytes {
        let (parts, body) = self.requests.try_recv().unwrap();
        assert_eq!(parts.method, "POST");
        assert_eq!(parts.uri, path);
        assert_eq!(parts.headers["host"], self.printer.peer.to_string());
        assert_eq!(parts.headers["content-type"], kind);
        assert_eq!(parts.headers["accept"], kind);
        for name in [
            "x-api-key",
            "authorization",
            "cookie",
            "proxy-authorization",
        ] {
            assert!(!parts.headers.contains_key(name));
        }
        body
    }

    fn json(&mut self) -> Value {
        serde_json::from_slice(&self.post("/webcam2/webrtc", JSON)).unwrap()
    }
}

#[tokio::test]
async fn camera_streamer_and_paxx_use_the_same_two_posts_but_different_acks() {
    for (id, ack, pt) in [
        ("rtc-abcd", json!({}), 102),
        ("47", json!({"type":"ok"}), 96),
    ] {
        let sdp = REMOTE.replace("96", &pt.to_string());
        let offer = json!({
            "type":"offer","id":id,"sdp":sdp,
            "iceServers":[{"urls":["stun:127.0.0.1:9"]}],
            "url":"http://127.0.0.1:9/other"
        });
        let mut fake = Fake::new(vec![json_reply(offer), json_reply(ack)]).await;
        let pending = fake.streamer().request().await.unwrap();
        let accepted = pending.offer.restrict(fake.printer.peer, true).unwrap();
        assert_eq!(accepted.formats[0].payload, pt);
        assert_eq!(
            fake.json(),
            json!({"type":"request","iceServers":[],"keepAlive":false,"timeout_s":900})
        );
        assert!(fake.requests.try_recv().is_err());
        let answer = sdp.replace("sendonly", "recvonly");
        pending.reply.answer(&answer).await.unwrap();
        assert_eq!(fake.json(), json!({"type":"answer","id":id,"sdp":answer}));
        assert!(fake.requests.try_recv().is_err());
    }
}

#[tokio::test]
async fn whep_posts_raw_sdp_once_and_does_not_follow_headers_or_sdp_destinations() {
    for (service, stream, endpoint) in [
        (
            GO,
            "/proxy/api/webrtc?src=case_2",
            "/proxy/api/webrtc?src=case_2",
        ),
        (MTX, "/camera/", "/camera/whep"),
        (MTX, "/camera/whep", "/camera/whep"),
    ] {
        let sdp = format!("{REMOTE}a=candidate:1 1 udp 100 127.0.0.1 9 typ host\r\n");
        let mut response = reply(
            StatusCode::CREATED,
            "Application/SDP; charset=UTF-8",
            sdp.clone(),
        );
        if service == MTX {
            response
                .headers_mut()
                .insert(header::LOCATION, "/other".parse().unwrap());
            response.headers_mut().insert(
                header::LINK,
                "<stun:127.0.0.1:9>; rel=ice-server".parse().unwrap(),
            );
        }
        let mut fake = Fake::new(vec![response]).await;
        let (answer, resource) = fake.whep(service, stream).offer(&local()).await.unwrap();
        assert!(resource.is_none());
        assert!(answer.restrict(fake.printer.peer, false).is_err());
        assert_eq!(fake.post(endpoint, SDP), local());
        assert!(fake.requests.try_recv().is_err());
    }
}

#[tokio::test]
async fn dropping_whep_only_deletes_a_session_on_the_same_endpoint() {
    let id = "3bc26199-11bf-4083-8da8-30fb043084b6";
    for (location, allowed) in [
        (format!("/cam/whep/{id}"), true),
        (format!("http://other.invalid/cam/whep/{id}"), false),
        (format!("/cam/whep/{id}?token=hidden"), false),
        (format!("/another/whep/{id}"), false),
        ("/cam/whep/not-a-session".into(), false),
    ] {
        let mut response = reply(StatusCode::CREATED, SDP, REMOTE);
        response
            .headers_mut()
            .insert(header::LOCATION, location.parse().unwrap());
        let mut fake = Fake::new(vec![response]).await;
        let (_, resource) = fake.whep(MTX, "/cam").offer(&local()).await.unwrap();
        fake.post("/cam/whep", SDP);
        assert_eq!(resource.is_some(), allowed);
        drop(resource);
        if allowed {
            let (parts, _) = tokio::time::timeout(POST_TIMEOUT, fake.requests.recv())
                .await
                .unwrap()
                .unwrap();
            assert_eq!(parts.method, "DELETE");
            assert_eq!(parts.uri, location.as_str());
            assert!(!parts.headers.contains_key("x-api-key"));
        }
    }
}

#[tokio::test]
async fn same_printer_and_known_read_endpoints_only() {
    let mut fake = Fake::new(vec![]).await;
    let mut disabled = entry(STREAMER, "/webcam/webrtc");
    disabled.enabled = false;
    assert!(fake.printer.signaling(&disabled).is_none());
    for (service, stream) in [
        (STREAMER, "/webcam/control"),
        (STREAMER, "http://127.0.0.2/webcam/webrtc"),
        (STREAMER, "http://127.0.0.1:1/webcam/webrtc"),
        (STREAMER, "/webcam/webrtc?token=test"),
        (GO, "/api/webrtc?dst=case"),
        (GO, "/api/webrtc?src=foo&dst=bar"),
        (GO, "/api/webrtc?src=http://127.0.0.1"),
        (GO, "/api/webrtc?src="),
        (MTX, "/whep"),
        (MTX, "/cam/whip"),
        (MTX, "/cam%2fwhep"),
        (MTX, "/cam#x"),
        ("webrtc-janus", "/webcam/webrtc"),
    ] {
        assert!(
            fake.printer.signaling(&entry(service, stream)).is_none(),
            "{stream}"
        );
    }
    let host = fake.printer.peer;
    for bad in [
        format!("http://user@{host}/webrtc"),
        format!("rtsp://{host}/webrtc"),
    ] {
        assert!(fake.printer.signaling(&entry(STREAMER, &bad)).is_none());
    }
    assert!(fake.requests.try_recv().is_err());
}

#[tokio::test]
async fn non_private_or_mismatched_peers_never_get_a_client() {
    let printer = |ip: &str| {
        Printer::new(
            Url::parse("http://printer.invalid:7125").unwrap(),
            ip.parse().unwrap(),
            false,
        )
        .unwrap()
    };
    for peer in [
        "8.8.8.8:7125",
        "169.254.169.254:7125",
        "[fd00:ec2::254]:7125",
        "127.0.0.1:7125",
    ] {
        assert!(printer(peer).signaling(&entry(MTX, "/camera")).is_none());
    }
    let p = printer("192.168.1.3:7125");
    assert!(p.signaling(&entry(MTX, "http://192.168.1.4/cam")).is_none());
    assert!(p.signaling(&entry(MTX, "/cam")).is_some());
    let literal = Url::parse("http://192.168.1.4/cam").unwrap();
    assert!(camera::pinned_http(&literal, p.peer.ip()).is_none());
}

#[tokio::test]
async fn pinning_preserves_host_without_needing_dns() {
    let mut fake = Fake::new(vec![reply(StatusCode::CREATED, SDP, REMOTE)]).await;
    let name = format!("printer.invalid:{}", fake.printer.peer.port());
    let url = Url::parse(&format!("http://{name}/cam/whep")).unwrap();
    let target = Target::new(url, fake.printer.peer.ip()).unwrap();
    Whep(target).offer(&local()).await.unwrap();
    let (req, _) = fake.requests.try_recv().unwrap();
    assert_eq!(req.headers["host"], name);
}

#[tokio::test]
async fn bad_offers_do_not_advance_to_an_answer() {
    for (key, value) in [
        ("type", json!("answer")),
        ("id", json!(3)),
        ("id", json!("")),
        ("id", json!("x".repeat(129))),
        ("error", json!("max clients")),
        ("sdp", json!("not sdp")),
        ("sdp", json!(REMOTE.replace("H264", "VP8"))),
    ] {
        let mut bad = offer();
        bad[key] = value;
        let mut fake = Fake::new(vec![json_reply(bad)]).await;
        assert!(matches!(
            fake.streamer().request().await,
            Err(Error::Invalid)
        ));
        fake.json();
        assert!(fake.requests.try_recv().is_err());
    }
}

#[tokio::test]
async fn neither_application_errors_nor_redirects_are_acknowledgements() {
    for ack in [
        json_reply(json!({"error":"client not found"})),
        json_reply(json!({"type":"ok","error":"failed"})),
        reply(StatusCode::OK, JSON, "not json"),
        reply(StatusCode::OK, "text/html", "{}"),
        redirect(),
    ] {
        let mut fake = Fake::new(vec![json_reply(offer()), ack]).await;
        let pending = fake.streamer().request().await.unwrap();
        assert!(pending.reply.answer(&local()).await.is_err());
        fake.json();
        fake.json();
        assert!(fake.requests.try_recv().is_err());
    }
}

fn redirect() -> Response {
    Response::builder()
        .status(StatusCode::TEMPORARY_REDIRECT)
        .header(header::LOCATION, "/other")
        .body(Body::empty())
        .unwrap()
}

#[tokio::test]
async fn reject_redirects_bad_status_non_sdp_and_oversized_chunked_bodies() {
    let chunks = futures::stream::iter([
        Ok::<_, std::io::Error>(REMOTE.to_owned()),
        Ok(" ".repeat(MAX_BODY)),
    ]);
    for response in [
        redirect(),
        reply(StatusCode::OK, SDP, REMOTE),
        reply(StatusCode::CREATED, "application/sdp-extra", REMOTE),
        reply(StatusCode::CREATED, SDP, vec![0xff]),
        reply(StatusCode::CREATED, SDP, Body::from_stream(chunks)),
    ] {
        let mut fake = Fake::new(vec![response]).await;
        assert!(fake.whep(MTX, "/cam").offer(&local()).await.is_err());
        fake.post("/cam/whep", SDP);
        assert!(fake.requests.try_recv().is_err());
    }
}

#[tokio::test]
async fn request_limits_include_json_escaping() {
    let mut fake = Fake::new(vec![json_reply(offer())]).await;
    let pending = fake.streamer().request().await.unwrap();
    fake.json();
    let answer = format!(
        "{}a=test:{}\r\n",
        local(),
        "\\".repeat(MAX_JSON_REQUEST / 2)
    );
    assert_eq!(pending.reply.answer(&answer).await, Err(Error::Invalid));
    for bad in [REMOTE.to_string(), "x".repeat(MAX_BODY + 1)] {
        assert!(fake.whep(MTX, "/cam").offer(&bad).await.is_err());
    }
    assert!(fake.requests.try_recv().is_err());
}

#[tokio::test]
async fn deadline_includes_a_stalled_response_body() {
    let chunks = futures::stream::iter([Ok::<_, std::io::Error>("v=0\r\n")])
        .chain(futures::stream::pending());
    let mut fake = Fake::new(vec![reply(
        StatusCode::CREATED,
        SDP,
        Body::from_stream(chunks),
    )])
    .await;
    let whep = fake.whep(MTX, "/cam");
    let task = tokio::spawn(async move { whep.offer(&local()).await });
    tokio::time::timeout(POST_TIMEOUT, fake.requests.recv())
        .await
        .unwrap()
        .unwrap();
    tokio::time::pause();
    let result = tokio::time::timeout(POST_TIMEOUT * 2, task)
        .await
        .unwrap()
        .unwrap();
    assert!(matches!(result, Err(Error::Unavailable)));
}
