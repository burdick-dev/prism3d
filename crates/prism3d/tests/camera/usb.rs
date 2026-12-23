//! A shared host camera is selected by an admin, but watched through the
//! printer like any other camera. Only the test pattern supplies USB frames.

use super::{App, Duration, Uuid, Value, anonymous, common, edit, json, listed, snapshot, within};
use axum::{Json, Router, routing::get};
use prism3d::Cameras;

const WAIT: Duration = Duration::from_secs(10);

fn connected() -> common::Options {
    common::Options {
        cameras: Cameras::new(WAIT).with_usb_test_pattern(),
        ..common::Options::default()
    }
}

async fn catalog(app: &App, status: u16) -> reqwest::Response {
    let response = reqwest::get(format!("{}/api/printers/usb-cameras", app.url))
        .await
        .unwrap();
    assert_eq!(response.status(), status);
    assert_eq!(response.headers()["cache-control"], "private, no-store");
    response
}

async fn device(app: &App) -> Uuid {
    let body: Value = catalog(app, 200).await.json().await.unwrap();
    let id: Uuid = body["devices"][0]["id"].as_str().unwrap().parse().unwrap();
    assert_eq!(
        body,
        json!({"devices":[{"id":id,"name":"USB test pattern"}]})
    );
    id
}

async fn add(app: &App, body: &Value) -> reqwest::Response {
    common::client()
        .post(format!("{}/api/printers", app.url))
        .json(body)
        .send()
        .await
        .unwrap()
}

async fn jpeg(app: &App, id: Uuid) -> bytes::Bytes {
    let response = snapshot(app, id).await;
    assert_eq!(response.status(), 200);
    assert_eq!(response.headers()["content-type"], "image/jpeg");
    assert_eq!(response.headers()["cache-control"], "no-store");
    let jpeg = response.bytes().await.unwrap();
    image::load_from_memory(&jpeg).expect("a decodable snapshot");
    jpeg
}

async fn live(app: &App, id: Uuid) {
    let mut socket = super::watch(app, id).await;
    let super::Message::Binary(frame) = super::next(&mut socket).await else {
        panic!("the USB WebSocket must send a JPEG");
    };
    image::load_from_memory(&frame).expect("a decodable USB frame");
    let mut stream = reqwest::get(format!("{}/api/printers/{id}/camera/mjpeg", app.url))
        .await
        .unwrap();
    assert_eq!(stream.status(), 200);
    assert_eq!(
        stream.headers()["content-type"],
        "multipart/x-mixed-replace; boundary=prism3d"
    );
    assert_eq!(stream.headers()["cache-control"], "no-store");
    // A frame may span several HTTP chunks, or two frames may arrive together.
    let mut buffered = Vec::new();
    for _ in 0..2 {
        let end = loop {
            if let Some(at) = buffered.windows(2).position(|pair| pair == b"\xff\xd9") {
                break at + 2;
            }
            buffered.extend_from_slice(&stream.chunk().await.unwrap().expect("another JPEG"));
        };
        let start = buffered.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
        let headers = std::str::from_utf8(&buffered[..start]).unwrap();
        let mut lines = headers.trim_start().split("\r\n");
        assert_eq!(lines.next(), Some("--prism3d"));
        assert_eq!(lines.next(), Some("Content-Type: image/jpeg"));
        image::load_from_memory(&buffered[start..end]).expect("a decodable video frame");
        buffered.drain(..end);
    }
}

#[tokio::test]
async fn only_admins_choose_or_see_a_usb_device_but_every_workshop_viewer_can_watch_it() {
    let db = common::database().await;
    let (_, id) = super::workshop(&db, "").await;
    let app = common::serve_with(&db.pool, connected()).await;
    let usb = device(&app).await;
    let source = format!("usb:{usb}");
    let selection = json!({"camera_source":source});
    assert_eq!(edit(&app, id, selection).await.status(), 204);
    let printer = listed(&app).await;
    assert_eq!(printer["camera_choices"]["source"], source);
    assert_eq!(
        printer["camera_config"],
        json!({"custom":false,"kind":"auto","usb_id":usb})
    );
    let revision: Uuid = printer["camera"]["revision"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    assert_eq!(
        printer["camera"],
        json!({"kind":"usb","shown":"USB camera","revision":revision})
    );

    let provider = common::test_provider();
    let member = common::session_cookie(&db.pool, provider.id).await;
    for (cookie, status) in [(None, 401), (Some(member), 403)] {
        let mut options = connected();
        options.providers.push(provider.clone());
        let viewer = anonymous::serve_with_cookie(&db.pool, options, cookie).await;
        let response = catalog(&viewer, status).await;
        assert!(!response.text().await.unwrap().contains(&usb.to_string()));
        let refused = edit(&viewer, id, json!({"forget_camera":true})).await;
        assert_eq!(refused.status(), status);
        let shared = listed(&viewer).await;
        assert_eq!(
            shared["camera"],
            json!({"kind":"usb","shown":"","revision":revision})
        );
        assert!(shared.get("camera_config").is_none());
        assert!(shared.get("camera_choices").is_none());
        assert!(!shared.to_string().contains(&usb.to_string())); // allow-text-assert: proves the device's identifier is absent from a viewer's listing
        within(WAIT, live(&viewer, id)).await;
        jpeg(&viewer, id).await;
    }
}

/// Moonraker has a working camera of its own. It must not be used as a
/// fallback just because the selected USB device is currently unplugged.
async fn moonraker() -> String {
    let router = Router::new()
        .route(
            "/server/info",
            get(|| async { Json(json!({"result":{"components":[]}})) }),
        )
        .route(
            "/printer/objects/query",
            get(|| async {
                Json(json!({"result":{"status":{"print_stats":{"state":"standby"}}}}))
            }),
        )
        .route(
            "/server/webcams/list",
            get(|| async {
                Json(json!({"result":{"webcams":[{
                    "uid":"front","enabled":true,"name":"Front",
                    "service":"mjpegstreamer","stream_url":"/stream"
                }]}}))
            }),
        )
        .route(
            "/stream",
            get(|| async {
                (
                    [("content-type", "multipart/x-mixed-replace; boundary=x")],
                    b"\xff\xd8front\xff\xd9".as_slice(),
                )
            }),
        );
    common::serve_fake(router).await
}

#[tokio::test]
async fn usb_selected_at_add_survives_unplug_and_recovery_until_explicitly_switched() {
    let db = common::database().await;
    let app = common::serve_with(&db.pool, connected()).await;
    let usb = device(&app).await;
    let address = moonraker().await;
    let source = format!("usb:{usb}");
    let draft =
        json!({"name":"U1","model":"snapmaker-u1","address":address,"camera_source":source});
    assert_eq!(add(&app, &draft).await.status(), 201);
    let saved =
        common::listed_when(&app, WAIT, |p| p["camera_choices"]["automatic"] == "front").await;
    let id = saved["id"].as_str().unwrap().parse().unwrap();
    assert_eq!(saved["camera_choices"]["source"], source);
    assert_eq!(saved["camera"]["kind"], "usb");
    jpeg(&app, id).await;

    let unplugged = common::serve(&db.pool).await;
    let rename = json!({"address":address,"name":"Renamed"});
    assert_eq!(edit(&unplugged, id, rename).await.status(), 204);
    let kept = listed(&unplugged).await;
    assert_eq!(kept["name"], "Renamed");
    assert_eq!(kept["camera"], saved["camera"]);
    assert_eq!(kept["camera_config"], saved["camera_config"]);
    assert_eq!(kept["camera_choices"]["source"], source);
    assert_eq!(super::image(&unplugged, id).await.0, 502);
    assert_eq!(snapshot(&unplugged, id).await.status(), 502);

    let reconnected = common::serve_with(&db.pool, connected()).await;
    assert_eq!(device(&reconnected).await, usb);
    within(WAIT, live(&reconnected, id)).await;
    jpeg(&reconnected, id).await;
    let automatic = json!({"address":address,"camera_source":"automatic"});
    assert_eq!(edit(&reconnected, id, automatic).await.status(), 204);
    let switched = listed(&reconnected).await;
    assert_eq!(switched["camera_choices"]["source"], "automatic");
    assert!(switched.get("camera_config").is_none());
    assert_eq!(switched["camera"]["shown"], "Front");
    let front = snapshot(&reconnected, id).await.bytes().await.unwrap();
    assert_eq!(&front[..], b"\xff\xd8front\xff\xd9");
}

async fn refused(response: reqwest::Response) {
    assert_eq!(response.status(), 422);
    assert_eq!(
        response.json::<Value>().await.unwrap()["error"],
        "usb_camera"
    );
}

#[tokio::test]
async fn invalid_or_conflicting_usb_choices_never_save_a_partial_printer() {
    let db = common::database().await;
    let app = common::serve_with(&db.pool, connected()).await;
    let source = format!("usb:{}", device(&app).await);
    let address = moonraker().await;
    let missing = format!("usb:{}", Uuid::new_v4());
    let draft =
        json!({"name":"U1","model":"snapmaker-u1","address":address,"camera_source":missing});
    refused(add(&app, &draft).await).await;
    assert!(listed(&app).await.is_null());

    let (_, id) = super::workshop(&db, "http://camera.test/stream").await;
    let before = listed(&app).await;
    for mut change in [
        json!({"camera_source":missing}),
        json!({"camera_source":"usb:not-a-uuid"}),
        json!({"camera_source":"usb:"}),
        json!({"camera_source":source,"camera":"http://other.test/feed"}),
        json!({"camera_source":source,"forget_camera":true}),
        json!({"camera_source":source,"camera_kind":"mjpeg"}),
    ] {
        change["name"] = json!("Not saved");
        refused(edit(&app, id, change.clone()).await).await;
        let after = listed(&app).await;
        for field in ["name", "camera", "camera_config", "camera_choices"] {
            assert_eq!(after[field], before[field], "{field} after {change}");
        }
    }
}

#[tokio::test]
async fn an_unplugged_device_cannot_be_newly_selected_but_can_be_cleared() {
    let (db, unplugged) = common::serve_with_database().await;
    let app = common::serve_with(&db.pool, connected()).await;
    let source = format!("usb:{}", device(&app).await);
    let address = moonraker().await;
    let selection = json!({
        "name":"U1","model":"snapmaker-u1","address":address,
        "camera_source":source,"snapshot_url":"http://still.test/frame"
    });
    refused(add(&unplugged, &selection).await).await;
    let manual = json!({
        "name":"U1","model":"snapmaker-u1","address":address,"camera":"http://manual.test/feed"
    });
    assert_eq!(add(&unplugged, &manual).await.status(), 201);
    let printer = listed(&unplugged).await;
    assert_eq!(printer["camera"]["shown"], "http://manual.test/feed");
    let id = printer["id"].as_str().unwrap().parse().unwrap();
    for clear in [
        json!({"address":address,"camera_source":"disabled"}),
        json!({"address":address,"forget_camera":true}),
    ] {
        refused(edit(&unplugged, id, selection.clone()).await).await;
        assert_eq!(edit(&app, id, selection.clone()).await.status(), 204);
        let saved = listed(&app).await;
        assert_eq!(saved["camera_choices"]["source"], source);
        assert_eq!(saved["camera_config"]["snapshot"], "http://still.test");
        assert_eq!(edit(&unplugged, id, clear).await.status(), 204);
        let removed = listed(&app).await;
        assert_eq!(removed["camera_choices"]["source"], "disabled");
        assert!(removed.get("camera_config").is_none());
        assert!(removed["camera"].is_null());
        assert_eq!(snapshot(&app, id).await.status(), 404);
    }
}

#[tokio::test]
async fn prusalink_can_use_a_separate_still_without_showing_its_key_while_usb_is_unplugged() {
    let db = common::database().await;
    let app = common::serve_with(&db.pool, connected()).await;
    let usb = device(&app).await;
    let printer = Router::new()
        .route(
            "/api/version",
            get(|| async { Json(json!({"api":"1.0.0"})) }),
        )
        .route(
            "/api/v1/status",
            get(|| async { Json(json!({"printer":{"state":"IDLE"}})) }),
        );
    let address = common::serve_fake(printer).await;
    let mut draft = json!({
        "name":"Core","model":"prusa-core-one","address":address,"camera_source":format!("usb:{usb}")
    });
    assert_eq!(add(&app, &draft).await.status(), 201);
    let saved = listed(&app).await;
    let id = saved["id"].as_str().unwrap().parse().unwrap();
    assert_eq!(saved["camera"]["kind"], "usb");
    let frame = jpeg(&app, id).await;
    let camera = common::serve_fake(Router::new().route(
        "/still",
        get(move || async move { ([("content-type", "image/jpeg")], frame) }),
    ))
    .await;
    let peer: std::net::SocketAddr = camera.parse().unwrap();
    let origin = format!("http://camera.invalid:{}", peer.port());
    draft["snapshot_url"] = json!(format!("{origin}/still?key=hidden"));
    assert_eq!(edit(&app, id, draft).await.status(), 204);
    let pair = listed(&app).await;
    assert_eq!(
        pair["camera_config"],
        json!({"custom":false,"kind":"auto","usb_id":usb,"snapshot":origin})
    );
    assert_eq!(pair["camera"]["revision"], saved["camera"]["revision"]);
    assert!(
        pair["camera"]["still_revision"]
            .as_str()
            .unwrap()
            .parse::<Uuid>()
            .is_ok()
    );
    assert!(!pair.to_string().contains("hidden")); // allow-text-assert: proves the still's key is absent from the listing
    within(WAIT, live(&app, id)).await;

    let options = common::Options {
        cameras: Cameras::with_fixture(WAIT, peer),
        ..common::Options::default()
    };
    let unplugged = common::serve_with(&db.pool, options).await;
    assert_eq!(super::image(&unplugged, id).await.0, 502);
    jpeg(&unplugged, id).await;
    let replace = json!({
        "name":"Core","model":"prusa-core-one","address":address,"camera":"http://new.test/feed"
    });
    assert_eq!(edit(&unplugged, id, replace).await.status(), 204);
    let replaced = listed(&app).await;
    assert_eq!(
        replaced["camera_config"],
        json!({"custom":true,"kind":"auto"})
    );
    assert_eq!(replaced["camera"]["shown"], "http://new.test/feed");
    assert_ne!(replaced["camera"]["revision"], saved["camera"]["revision"]);
}

#[tokio::test]
async fn a_bambu_only_returns_to_its_own_camera_when_usb_is_forgotten() {
    let db = common::database().await;
    let chamber = super::chamber_camera(super::ACCESS_CODE).await;
    let port = chamber.parse::<std::net::SocketAddr>().unwrap().port();
    let (unplugged, id) = super::bambu_printer(&db, "bambu-a1", port).await;
    let app = common::serve_with(&db.pool, connected()).await;
    let usb = device(&app).await;
    let mut change = json!({"name":"A1","model":"bambu-a1","address":"127.0.0.1:9"});
    let mut select = change.clone();
    select["camera_source"] = json!(format!("usb:{usb}"));
    assert_eq!(edit(&app, id, select).await.status(), 204);
    let saved = listed(&app).await;
    assert_eq!(saved["camera_config"]["usb_id"], usb.to_string());
    assert_eq!(saved["camera"]["kind"], "usb");
    jpeg(&app, id).await;
    assert_eq!(snapshot(&unplugged, id).await.status(), 502);
    change["forget_camera"] = json!(true);
    assert_eq!(edit(&unplugged, id, change).await.status(), 204);
    let reverted = listed(&app).await;
    assert!(reverted.get("camera_config").is_none());
    assert_eq!(reverted["camera"]["kind"], "mjpeg");
    let frame = snapshot(&unplugged, id).await.bytes().await.unwrap();
    assert!(frame.starts_with(b"\xff\xd8chamber "));
}
