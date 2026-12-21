use axum::Router;
use axum::extract::Request;
use axum::http::StatusCode;
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio::sync::mpsc;

use super::*;

fn printer(address: &str, peer: &str, is_u1: bool) -> Printer {
    Printer::new(Url::parse(address).unwrap(), peer.parse().unwrap(), is_u1).unwrap()
}

fn local() -> Printer {
    printer("http://printer.local:7125", "192.168.1.7:7125", false)
}

fn camera(uid: &str) -> Value {
    json!({
        "uid": uid, "name": "Workshop", "service": "mjpegstreamer",
        "enabled": true, "stream_url": "/webcam/?action=stream"
    })
}

fn report(entries: Value) -> String {
    json!({"result": {"webcams": entries}}).to_string()
}

#[test]
fn preserves_order_identity_and_orientation_without_using_disabled_or_unsupported_streams() {
    let body = report(json!([
        {
            "uid":"341778f9-387f-455b-8b69-ff68442d41d9", "name":"Tür 2 (USB)",
            "service":"MJPEG", "enabled":true, "rotation":270, "aspect_ratio":"16:9",
            "flip_horizontal":true, "flip_vertical":true, "stream_url":"webcam/live.mjpg",
            "extra_data":{"ignore":"private"}
        },
        {"uid":"off","name":"Back","service":"rtsp","enabled":false,"stream_url":"rtsp://printer.local/live"},
        {"uid":"still","name":"Top","service":"mjpegstreamer","enabled":true,"snapshot_url":"/still"},
        {"uid":"rtc","name":"Side","service":"webrtc-camerastreamer","enabled":true,"stream_url":"/webcam/webrtc"},
        {"uid":"new","name":"New","service":"novel","enabled":true,"stream_url":"/cam.mjpg"},
        {"uid":"unsafe","name":"Other","service":"mjpeg","enabled":true,"stream_url":"http://192.168.1.8/cam"},
        camera("front_2")
    ]));
    let cameras = local().parse(body.as_bytes()).unwrap();
    assert_eq!(
        cameras[0],
        Webcam {
            uid: "341778f9-387f-455b-8b69-ff68442d41d9".to_owned(),
            name: "Tür 2 (USB)".to_owned(),
            service: "mjpeg".to_owned(),
            enabled: true,
            url: Some("http://printer.local/webcam/live.mjpg".to_owned()),
            signaling: None,
            peer: "192.168.1.7".parse().unwrap(),
            rotation: 270,
            flip_horizontal: true,
            flip_vertical: true,
            aspect_ratio: Some("16:9".to_owned()),
        }
    );
    assert!(!cameras[1].enabled);
    assert_eq!(cameras[2].service, "snapshot");
    assert_eq!(cameras[3].service, "webrtc-camerastreamer");
    assert!(cameras[3].signaling.is_some());
    assert!(cameras[3].playable());
    assert_eq!(cameras[4].service, "novel");
    assert!(cameras[1..6].iter().all(|camera| camera.url.is_none()));
    assert_eq!(cameras[6].uid, "front_2");
    assert_eq!(
        cameras[6].url.as_deref(),
        Some("http://printer.local/webcam/?action=stream")
    );
    assert_eq!(cameras[6].rotation, 0);
    assert!(!cameras[6].flip_horizontal && !cameras[6].flip_vertical);
    assert_eq!(cameras[6].aspect_ratio, None);
}

#[test]
fn invalid_orientation_cannot_supply_arbitrary_layout_values() {
    for ratio in [
        "", "4", "0:1", "1:0", "04:3", "4:3:2", "4:-1", "1:+2", "10000:1", "4:3;",
    ] {
        let mut entry = camera("test");
        entry["rotation"] = json!(-90);
        entry["aspect_ratio"] = json!(ratio);
        let cameras = local().parse(report(json!([entry])).as_bytes()).unwrap();
        assert_eq!(cameras[0].aspect_ratio, None);
        assert_eq!(cameras[0].rotation, 0);
    }
    assert!(valid_ratio("1920:1080"));
}

#[test]
fn only_an_explicit_empty_report_clears_the_list() {
    assert_eq!(local().parse(report(json!([])).as_bytes()), Some(vec![]));
    for body in ["{", "{}", r#"{"result":{}}"#, r#"{"webcams":[]}"#] {
        assert!(local().parse(body.as_bytes()).is_none());
    }
    for entries in [
        json!(null),
        json!({}),
        json!([{}]),
        json!([camera("a"), camera("a")]),
    ] {
        assert!(local().parse(report(entries).as_bytes()).is_none());
    }
    let entries = (0..=MAX_CAMERAS).map(|i| camera(&i.to_string())).collect();
    assert!(
        local()
            .parse(report(Value::Array(entries)).as_bytes())
            .is_none()
    );
}

#[test]
fn never_truncate_or_repair_identity_or_show_addresses_as_labels() {
    assert!(valid_uid(&"x".repeat(128)));
    for uid in [
        "", "x ", " x", "a b", "a\n", "../x", "x?key", "x.y", "%20", "é", "http://x",
    ] {
        assert!(!valid_uid(uid));
    }
    for (field, value) in [
        ("uid", json!("x".repeat(129))),
        ("service", json!("x".repeat(49))),
        ("service", json!("rtsp://cam/live")),
        ("stream_url", json!("x".repeat(MAX_URL + 1))),
        ("snapshot_url", json!("x".repeat(MAX_URL + 1))),
        ("stream_url", json!("Workshop")),
        ("snapshot_url", json!("test")),
        ("enabled", json!("false")),
        ("enabled", Value::Null),
    ] {
        let mut entry = camera("test");
        entry[field] = value;
        let body = report(json!([camera("good"), entry]));
        assert!(local().parse(body.as_bytes()).is_none(), "{field}");
    }
}

#[test]
fn one_bad_label_does_not_hide_other_cameras_or_leak_a_url() {
    for name in [
        " ",
        "USB\nCase",
        "http://cam/feed?password=example",
        &"x".repeat(129),
    ] {
        let mut first = camera("first");
        first["name"] = json!("Camera 1.0");
        let mut second = camera("second");
        second["name"] = json!(name);
        let list = local()
            .parse(report(json!([first, second])).as_bytes())
            .unwrap();
        assert_eq!(list[0].name, "Camera 1.0");
        assert_eq!(list[1].name, "Camera 2");
        assert_eq!(list[0].peer.to_string(), "192.168.1.7");
    }
}

#[test]
fn uses_the_web_origin_and_pins_both_transports_to_the_direct_peer() {
    let proxy = printer("https://printer.local:8443", "10.0.0.10:8443", false);
    assert_eq!(
        proxy.playable("mjpeg", "stream?key=a%2Fb&v=1").as_deref(),
        Some("https://printer.local:8443/stream?key=a%2Fb&v=1")
    );
    assert_eq!(
        local()
            .playable("mjpeg", "http://printer.local:8080/live")
            .as_deref(),
        Some("http://printer.local:8080/live")
    );
    for host in ["PRINTER.local", "192.168.1.7"] {
        let url = format!("rtsp://{host}:8554/stream?channel=1");
        assert_eq!(
            local().playable("rtsp", &url).as_deref(),
            Some("rtsp://192.168.1.7:8554/stream?channel=1")
        );
    }
    let ipv6 = printer("https://[fd00::10]:7125", "[fd00::10]:7125", false);
    assert_eq!(
        ipv6.playable("mjpg", "/feed").as_deref(),
        Some("https://[fd00::10]/feed")
    );
}

#[test]
fn paxx_alternative_requires_u1_service_and_known_paths_on_its_web_origin() {
    let u1 = printer("http://printer.local:7125", "192.168.1.7:7125", true);
    let service = "webrtc-camerastreamer";
    assert_eq!(
        u1.playable(service, "/webcam/webrtc").as_deref(),
        Some("http://printer.local/webcam/stream.mjpg")
    );
    assert_eq!(
        u1.playable(service, "http://printer.local/webcam2/webrtc?key=1")
            .as_deref(),
        Some("http://printer.local/webcam2/stream.mjpg?key=1")
    );
    for url in [
        "http://printer.local:7125/webcam/webrtc",
        "https://printer.local/webcam/webrtc",
        "http://192.168.1.8/webcam/webrtc",
        "/other/webrtc",
        "/webcam/player",
        "/webcam3/webrtc",
    ] {
        assert!(u1.playable(service, url).is_none());
    }
    assert!(u1.playable("webrtc", "/webcam/webrtc").is_none());
    assert!(local().playable(service, "/webcam/webrtc").is_none());
}

#[test]
fn rejects_unsafe_or_incompatible_streams() {
    for url in [
        "",
        "https:broken",
        "http:///printer.local/live",
        "//printer.local/live",
        "/.//printer.local/live",
        "/\\printer.local/live",
        "/cam\n",
        " /cam",
        "/cam#",
        "?action=stream",
        "http://user:pass@printer.local/feed",
        "http://@printer.local/feed",
        "http://printer.local:0/live",
        "http://printer.local.attacker.test/feed",
        "http://127.0.0.1/live",
        "http://[::1]/live",
        "http://[::ffff:127.0.0.1]/live",
        "http://169.254.169.254/latest",
        "http://10.0.0.1/live",
        "http://8.8.8.8/live",
        "file:///tmp/stream",
        "ftp://printer.local/live",
        "javascript:alert(1)",
        "/cam.m3u8",
        "/webcam/webrtc",
        "/snapshot.JPG",
        "/snapshot",
        "/webcam?action=snapshot",
        "rtsp://printer.local/feed",
    ] {
        assert!(local().playable("mjpeg", url).is_none(), "{url}");
    }
    for url in [
        "/live",
        "rtsp://other/live",
        "rtsp://user@printer.local/live",
        "rtsps://printer.local/live",
    ] {
        assert!(local().playable("rtsp", url).is_none());
    }
}

#[test]
fn matching_hostnames_do_not_override_the_actual_peer() {
    for peer in [
        "127.0.0.1:7125",
        "169.254.169.254:7125",
        "100.100.100.200:7125",
        "8.8.8.8:7125",
        "224.0.0.1:7125",
        "[::1]:7125",
        "[fe80::1]:7125",
        "[fd00:ec2::254]:7125",
        "[fd20:ce::254]:7125",
        "[ff02::1]:7125",
    ] {
        let printer = printer("http://printer.local:7125", peer, false);
        assert!(printer.playable("mjpeg", "/stream").is_none(), "{peer}");
    }
    let proxy = printer("http://127.0.0.1:4408", "127.0.0.1:4408", false);
    let mismatched = printer("http://127.0.0.1:4408", "127.0.0.2:4408", false);
    assert!(mismatched.playable("mjpeg", "/stream").is_none());
    assert!(
        proxy
            .playable("mjpeg", "http://127.0.0.1:4408/stream")
            .is_some()
    );
    assert!(
        proxy
            .playable("mjpeg", "http://127.0.0.1:4409/stream")
            .is_none()
    );
    assert!(
        proxy
            .playable("mjpeg", "http://127.0.0.2:4408/stream")
            .is_none()
    );
}

async fn fixture(status: StatusCode, body: String) -> (String, mpsc::UnboundedReceiver<Request>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let (sent, received) = mpsc::unbounded_channel();
    let app = Router::new().fallback(move |req: Request| {
        sent.send(req).unwrap();
        let body = body.clone();
        async move { (status, [("location", "/another")], body) }
    });
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (address, received)
}

#[tokio::test]
async fn sends_only_a_keyed_list_get_and_never_checks_the_stream_or_snapshot() {
    let mut entry = camera("one");
    entry["snapshot_url"] = json!("/snapshot.jpg");
    let (address, mut requests) = fixture(StatusCode::OK, report(json!([entry]))).await;
    let cameras = discover(&address, Some(" test-key "), false).await.unwrap();
    let req = requests.try_recv().unwrap();
    assert_eq!(req.method(), "GET");
    assert_eq!(req.uri(), "/server/webcams/list");
    assert_eq!(req.headers()["x-api-key"], "test-key");
    assert!(requests.try_recv().is_err());
    assert_eq!(
        cameras[0].url.as_deref(),
        Some(format!("{address}/webcam/?action=stream").as_str())
    );
}

#[tokio::test]
async fn redirect_failure_malformed_or_oversized_body_is_not_an_empty_list() {
    let empty = report(json!([]));
    for (status, body) in [
        (StatusCode::FOUND, empty.clone()),
        (StatusCode::NOT_FOUND, empty.clone()),
        (StatusCode::OK, format!("{empty}{}", " ".repeat(MAX_BYTES))),
        (StatusCode::OK, "{".to_owned()),
    ] {
        let (address, mut requests) = fixture(status, body).await;
        assert!(discover(&address, None, false).await.is_none());
        assert!(
            !requests
                .try_recv()
                .unwrap()
                .headers()
                .contains_key("x-api-key")
        );
        assert!(requests.try_recv().is_err());
    }
    let (address, mut requests) = fixture(StatusCode::OK, empty).await;
    assert!(
        discover(&format!("{address}/other"), None, false)
            .await
            .is_none()
    );
    assert!(requests.try_recv().is_err());
    assert_eq!(discover(&address, None, false).await, Some(vec![]));
}

#[tokio::test]
async fn optional_list_does_not_hold_up_monitoring_when_the_peer_stalls() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let task = tokio::spawn(async move { discover(&address, None, false).await });
    let _connection = tokio::time::timeout(Duration::from_secs(2), listener.accept())
        .await
        .unwrap()
        .unwrap();
    tokio::time::pause();
    let reply = tokio::time::timeout(Duration::from_secs(2), task).await;
    assert!(reply.unwrap().unwrap().is_none());
}
