//! Only an explicit request for a private binding may read the latest cloud JPEG.
//! No request here opens a Buddy3D feed.

use base64::{Engine, engine::general_purpose::STANDARD};
use reqwest::{Response, StatusCode, header};
use serde_json::{Value, json};
use sqlx::types::chrono::DateTime;
use uuid::Uuid;

use super::enrollment::{SERIAL, target};
use super::{Workshop, common, edit::edit_body, fake, poll};

const CAPTURED: &str = "2026-12-21T12:34:56+01:00";
const CAPTURE_HEADER: &str = "x-prusa-captured-at";
const AGE_HEADER: &str = "x-prusa-age-seconds";

fn schema() -> Value {
    json!({
        "type":"object", "required":["printer_id"],
        "properties":{
            "printer_id":{"type":"string"},
            "organization_id":{"anyOf":[{"type":"string"},{"type":"null"}],"default":null}
        }
    })
}

fn jpeg() -> Vec<u8> {
    let mut bytes = Vec::new();
    jpeg_encoder::Encoder::new(&mut bytes, 90)
        .encode(&[96; 8 * 8 * 3], 8, 8, jpeg_encoder::ColorType::Rgb)
        .unwrap();
    bytes
}

fn metadata() -> Value {
    json!({
        "printer_id":"a", "camera_id":format!("{}camera", fake::PRIVATE),
        "captured_at":CAPTURED, "age_seconds":37
    })
}

fn snapshot(data: Value) -> Value {
    json!({"content":[
        {"type":"image","mimeType":"image/jpeg","data":STANDARD.encode(jpeg())},
        {"type":"text","text":data.to_string()}
    ]})
}

fn enable_camera(w: &Workshop) {
    w.prusa.advertise_snapshots(vec![schema()]);
    w.prusa.snapshot(snapshot(metadata()));
}

async fn enrolled_member(w: &Workshop) -> (Uuid, Value) {
    let owner = common::add_profile(&w.pool, "Ada").await;
    let (_, printer) = w.enrolled(owner).await;
    enable_camera(w);
    (owner, printer)
}

fn preference(printer: &Value, enabled: bool) -> Value {
    let mut body = edit_body(printer);
    body["cloud_snapshots"] = json!(enabled);
    body
}

fn private_headers(reply: &Response, status: StatusCode) {
    assert_eq!(reply.status(), status);
    let headers = reply.headers();
    assert_eq!(headers[header::CACHE_CONTROL], "no-store");
    for value in headers.values() {
        assert!(!String::from_utf8_lossy(value.as_bytes()).contains(fake::PRIVATE));
    }
    // Only an image says when it was taken, and nothing else of Prusa's is passed on.
    let mut prusa: Vec<_> = headers
        .keys()
        .filter_map(|name| name.as_str().strip_prefix("x-prusa-"))
        .collect();
    prusa.sort_unstable();
    if status == StatusCode::OK {
        assert_eq!(prusa, ["age-seconds", "captured-at"]);
    } else {
        assert_eq!(prusa, [""; 0]);
    }
}

async fn image(reply: Response) {
    private_headers(&reply, StatusCode::OK);
    let headers = reply.headers();
    assert_eq!(headers[header::CONTENT_TYPE], "image/jpeg");
    assert_eq!(headers[AGE_HEADER], "37");
    assert_eq!(
        DateTime::parse_from_rfc3339(headers[CAPTURE_HEADER].to_str().unwrap()).unwrap(),
        DateTime::parse_from_rfc3339(CAPTURED).unwrap()
    );
    // The server decodes and re-encodes pixels to strip provider metadata.
    let bytes = reply.bytes().await.unwrap();
    let pixels = image::load_from_memory_with_format(&bytes, image::ImageFormat::Jpeg)
        .unwrap()
        .to_rgb8();
    assert_eq!(pixels.dimensions(), (8, 8));
    assert!(pixels.as_raw().iter().all(|value| value.abs_diff(96) <= 2));
}

async fn denied(reply: Response, status: StatusCode) {
    private_headers(&reply, status);
    let bytes = reply.bytes().await.unwrap();
    let body = std::str::from_utf8(&bytes).expect("no binary on failure");
    for secret in [fake::PRIVATE, SERIAL, CAPTURED, &STANDARD.encode(jpeg())] {
        assert!(!body.contains(secret));
    }
}

#[tokio::test]
async fn only_an_explicit_request_reads_one_image_in_the_verified_session_without_refreshing() {
    let db = common::database().await;
    let w = Workshop::new(&db.pool).await;
    let owner = common::add_profile(&db.pool, "Ada").await;
    enable_camera(&w);
    let (account, printer) = w.enrolled(owner).await;
    assert_eq!(printer["can_manage_camera"], false);
    assert_eq!(printer["cloud_snapshots"], true);
    w.action(owner, "printers", &account, StatusCode::OK).await;
    assert_eq!(
        w.update(owner, "refresh", &printer).await,
        StatusCode::NO_CONTENT
    );
    poll::age(&db.pool).await;
    let details = w.prusa.calls().details.len();
    assert_eq!(
        poll::poll(&w, owner, &account).await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(w.prusa.calls().details.len(), details + 1);
    let saved = w.fleet(owner).await;
    let before = w.prusa.calls();
    assert_eq!(before.snapshots(), 0);

    w.prusa.detail(
        "a",
        json!({
            "id":"a","organization_id":42,"online":true,"serial_number":SERIAL,
            "state":"PRINTING","bed_temperature_c":60
        }),
    );
    image(w.post_printer(owner, "snapshot", &target(&printer)).await).await;
    let after = w.prusa.calls();
    let tools = &after.tools[before.tools.len()..];
    assert_eq!(
        tools
            .iter()
            .map(|call| call.name.as_str())
            .collect::<Vec<_>>(),
        ["auth_me", "printer_list", "printer_get", "camera_snapshot"]
    );
    assert_ne!(tools[0].session, before.tools.last().unwrap().session);
    for call in tools {
        assert_eq!(call.session, tools[0].session);
        assert_eq!(call.bearer, format!("Bearer {}home", fake::PRIVATE));
    }
    assert_eq!(
        tools[2].arguments,
        json!({"printer_id":"a","organization_id":42})
    );
    assert_eq!(
        tools[3].arguments,
        json!({"printer_id":"a","organization_id":"42"})
    );
    assert_eq!(w.fleet(owner).await, saved);
}

#[tokio::test]
async fn a_member_can_disable_and_reenable_their_own_snapshots_without_affecting_buddy3d() {
    let db = common::database().await;
    let w = Workshop::new(&db.pool).await;
    let (owner, printer) = enrolled_member(&w).await;
    let other = w.admin("Bob").await;
    let (_, admin_printer) = w.enrolled(other).await;
    let mut saved = w.save_camera(other, &admin_printer, "192.168.40.20").await;
    let body = target(&printer);
    let fetch = || w.post_printer(owner, "snapshot", &body);
    let off = preference(&printer, false);
    assert_eq!(w.edit(other, &off).await, StatusCode::CONFLICT);
    assert_eq!(w.fleet(owner).await, std::slice::from_ref(&printer));

    let before = w.prusa.calls();
    assert_eq!(w.edit(owner, &off).await, StatusCode::NO_CONTENT);
    assert_eq!(
        w.edit(owner, &edit_body(&printer)).await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(w.fleet(owner).await[0]["cloud_snapshots"], false);
    denied(fetch().await, StatusCode::CONFLICT).await;
    assert_eq!(w.prusa.calls(), before);
    image(w.post_printer(other, "snapshot", &target(&saved)).await).await;
    // A configured LAN camera neither bypasses the cloud opt-out nor gets removed.
    assert_eq!(
        w.edit(other, &preference(&saved, false)).await,
        StatusCode::NO_CONTENT
    );
    saved["cloud_snapshots"] = json!(false);
    let before = w.prusa.calls();
    assert_eq!(
        w.update(other, "snapshot", &saved).await,
        StatusCode::CONFLICT
    );
    assert_eq!(w.prusa.calls(), before);
    assert_eq!(
        w.edit(owner, &preference(&printer, true)).await,
        StatusCode::NO_CONTENT
    );
    image(fetch().await).await;
    assert_eq!(w.fleet(other).await, [saved]);
}

#[tokio::test]
async fn only_same_origin_owner_requests_for_a_current_binding_can_contact_prusa() {
    let db = common::database().await;
    let w = Workshop::new(&db.pool).await;
    let (owner, printer) = enrolled_member(&w).await;
    let other = w.admin("Bob").await;
    let (_, other_printer) = w.enrolled(other).await;
    let before = w.prusa.calls();
    let body = target(&printer);
    let request = || {
        common::client()
            .post(format!("{}/snapshot", w.fleet_url()))
            .json(&body)
    };
    let guest = request().header(header::ORIGIN, &w.origin);
    denied(guest.send().await.unwrap(), StatusCode::UNAUTHORIZED).await;
    let cookie = w.cookie(owner).await;
    let signed = || request().header(header::COOKIE, &cookie);
    for req in [
        signed(),
        signed().header(header::ORIGIN, "https://other.invalid"),
    ] {
        denied(req.send().await.unwrap(), StatusCode::FORBIDDEN).await;
    }
    for field in ["printer_id", "organization_id", "camera_id"] {
        let mut forged = body.clone();
        forged[field] = json!("other");
        denied(
            w.post_printer(owner, "snapshot", &forged).await,
            StatusCode::UNPROCESSABLE_ENTITY,
        )
        .await;
    }
    for field in ["id", "account_id", "revision"] {
        let mut mixed = body.clone();
        mixed[field] = other_printer[field].clone();
        denied(
            w.post_printer(owner, "snapshot", &mixed).await,
            StatusCode::CONFLICT,
        )
        .await;
    }
    denied(
        w.post_printer(other, "snapshot", &body).await,
        StatusCode::CONFLICT,
    )
    .await;
    sqlx::query("delete from profile_sign_ins where profile_id = $1")
        .bind(owner)
        .execute(&db.pool)
        .await
        .unwrap();
    denied(
        w.post_printer(owner, "snapshot", &body).await,
        StatusCode::UNAUTHORIZED,
    )
    .await;
    assert_eq!(w.prusa.calls(), before);
}

#[tokio::test]
async fn an_identity_change_stops_before_listing_and_the_revoked_grant_cannot_read_again() {
    let db = common::database().await;
    let w = Workshop::new(&db.pool).await;
    let (owner, printer) = enrolled_member(&w).await;
    let body = target(&printer);
    let fetch = || w.post_printer(owner, "snapshot", &body);
    let before = w.prusa.calls();
    w.prusa.change_identity("other");
    denied(fetch().await, StatusCode::CONFLICT).await;
    let after = w.prusa.calls();
    assert_eq!(after.verified.len(), before.verified.len() + 1);
    assert_eq!(after.listed, before.listed);
    assert_eq!(after.snapshots(), 0);
    assert_eq!(w.only_account(owner).await.status, "expired");
    denied(fetch().await, StatusCode::CONFLICT).await;
    assert_eq!(w.prusa.calls(), after);
}

#[tokio::test]
async fn a_missing_duplicate_or_incompatible_camera_tool_is_never_called() {
    let db = common::database().await;
    let w = Workshop::new(&db.pool).await;
    let (owner, printer) = enrolled_member(&w).await;
    let body = target(&printer);
    let fetch = || w.post_printer(owner, "snapshot", &body);
    let mut unsupported = schema();
    unsupported["required"] = json!(["printer_id", "camera_id"]);
    for schemas in [vec![], vec![schema(), schema()], vec![unsupported]] {
        w.prusa.advertise_snapshots(schemas);
        denied(fetch().await, StatusCode::BAD_GATEWAY).await;
        assert_eq!(w.prusa.calls().snapshots(), 0);
    }
    assert_eq!(w.only_account(owner).await.status, "connected");
    enable_camera(&w);
    image(fetch().await).await;
}

#[tokio::test]
async fn only_fresh_listing_and_detail_evidence_for_the_enrolled_machine_allows_a_camera_call() {
    let db = common::database().await;
    let w = Workshop::new(&db.pool).await;
    let (owner, printer) = enrolled_member(&w).await;
    let body = target(&printer);
    let fetch = || w.post_printer(owner, "snapshot", &body);
    let before = w.prusa.calls();
    w.prusa.offer_printers(json!({"structuredContent":{"items":[
        {"id":"a","name":"A","organization_id":43}
    ]}}));
    denied(fetch().await, StatusCode::BAD_GATEWAY).await;
    assert_eq!(w.prusa.calls().details, before.details);
    w.offer();
    w.prusa.reject_detail(StatusCode::SERVICE_UNAVAILABLE);
    denied(fetch().await, StatusCode::BAD_GATEWAY).await;
    for detail in [
        json!({"id":"b","organization_id":42,"online":true,"serial":SERIAL}),
        json!({"id":"a","organization_id":43,"online":true,"serial":SERIAL}),
        json!({"id":"a","organization_id":42,"online":true,"serial":"CZPX0422X003XC01235"}),
    ] {
        w.prusa.detail("a", detail);
        denied(fetch().await, StatusCode::BAD_GATEWAY).await;
    }
    assert_eq!(w.prusa.calls().snapshots(), 0);
    assert_eq!(w.fleet(owner).await, [printer]);
}

#[tokio::test]
async fn malformed_camera_results_and_provider_errors_never_return_or_publish_a_partial_image() {
    let db = common::database().await;
    let w = Workshop::new(&db.pool).await;
    let (owner, printer) = enrolled_member(&w).await;
    let body = target(&printer);
    let fetch = || w.post_printer(owner, "snapshot", &body);
    let valid = snapshot(metadata());
    let image_block = &valid["content"][0];
    let text = &valid["content"][1];
    for reply in [
        json!({"isError":true, "content":valid["content"]}),
        json!({"content":[image_block]}),
        json!({"content":[text]}),
        json!({"content":[image_block,image_block,text]}),
        json!({"content":[image_block,text,text]}),
        json!({"content":[image_block,{"type":"text","text":fake::PRIVATE}]}),
        json!({"content":[{"type":"image","mimeType":"image/jpeg","data":"!bad!"},text]}),
        json!({"content":[{"type":"image","mimeType":"image/jpeg","data":STANDARD.encode(fake::PRIVATE)},text]}),
        json!({"content":[{"type":"image","mimeType":"image/png","data":image_block["data"]},text]}),
    ] {
        w.prusa.snapshot(reply);
        denied(fetch().await, StatusCode::BAD_GATEWAY).await;
    }
    for (field, value) in [
        ("printer_id", json!("b")),
        ("camera_id", Value::Null),
        ("captured_at", json!("not a timestamp")),
        ("age_seconds", json!(-1)),
        ("age_seconds", json!(1.5)),
    ] {
        let mut data = metadata();
        data[field] = value;
        w.prusa.snapshot(snapshot(data));
        denied(fetch().await, StatusCode::BAD_GATEWAY).await;
    }
    w.prusa.snapshot(valid);
    w.prusa.reject_snapshot(StatusCode::UNAUTHORIZED);
    denied(fetch().await, StatusCode::BAD_GATEWAY).await;
    w.prusa.reject_snapshot(StatusCode::SERVICE_UNAVAILABLE);
    denied(fetch().await, StatusCode::BAD_GATEWAY).await;
    w.prusa.reject_snapshot(StatusCode::TOO_MANY_REQUESTS);
    denied(fetch().await, StatusCode::TOO_MANY_REQUESTS).await;
    let throttled = w.prusa.calls();
    denied(fetch().await, StatusCode::TOO_MANY_REQUESTS).await;
    assert_eq!(w.prusa.calls(), throttled);
    assert_eq!(w.fleet(owner).await, [printer]);
    assert_eq!(w.only_account(owner).await.status, "connected");
}

#[tokio::test]
async fn losing_the_workshop_session_stops_a_pending_read_and_discards_a_late_image() {
    let db = common::database().await;
    let w = Workshop::new(&db.pool).await;
    let (owner, printer) = enrolled_member(&w).await;
    let body = target(&printer);
    for requested in [false, true] {
        if requested {
            w.prusa.pause_next_snapshot();
        } else {
            w.prusa.pause_next_detail();
        }
        let revoke = async {
            poll::waiting(&w).await;
            sqlx::query("delete from profile_sign_ins where profile_id = $1")
                .bind(owner)
                .execute(&db.pool)
                .await
                .unwrap();
            // A new login by the same profile cannot authorize this request.
            w.cookies.lock().await.remove(&owner);
            w.cookie(owner).await;
            w.prusa.resume.notify_one();
        };
        let (reply, ()) = tokio::join!(w.post_printer(owner, "snapshot", &body), revoke);
        denied(reply, StatusCode::UNAUTHORIZED).await;
        assert_eq!(w.prusa.calls().snapshots(), usize::from(requested));
    }
    image(w.post_printer(owner, "snapshot", &body).await).await;
}

#[tokio::test]
async fn a_busy_connection_refuses_another_request_and_disabling_discards_the_inflight_image() {
    let db = common::database().await;
    let w = Workshop::new(&db.pool).await;
    let (owner, printer) = enrolled_member(&w).await;
    let body = target(&printer);
    let fetch = || w.post_printer(owner, "snapshot", &body);
    w.prusa.pause_next_snapshot();
    let disable = async {
        poll::waiting(&w).await;
        let busy = w.prusa.calls();
        assert_eq!(busy.snapshots(), 1);
        denied(fetch().await, StatusCode::CONFLICT).await;
        assert_eq!(w.prusa.calls(), busy);
        assert_eq!(
            w.edit(owner, &preference(&printer, false)).await,
            StatusCode::NO_CONTENT
        );
        w.prusa.resume.notify_one();
    };
    let (reply, ()) = tokio::join!(fetch(), disable);
    denied(reply, StatusCode::CONFLICT).await;
    assert_eq!(w.fleet(owner).await[0]["cloud_snapshots"], false);
    assert_eq!(
        w.edit(owner, &preference(&printer, true)).await,
        StatusCode::NO_CONTENT
    );
    image(fetch().await).await;
}

#[tokio::test]
async fn disconnect_discards_the_inflight_image_and_does_not_restore_access() {
    let db = common::database().await;
    let w = Workshop::new(&db.pool).await;
    let owner = common::add_profile(&db.pool, "Ada").await;
    let (account, printer) = w.enrolled(owner).await;
    enable_camera(&w);
    let body = target(&printer);
    w.prusa.pause_next_snapshot();
    let disconnect = async {
        poll::waiting(&w).await;
        w.action(owner, "disconnect", &account, StatusCode::NO_CONTENT)
            .await;
        w.prusa.resume.notify_one();
    };
    let (reply, ()) = tokio::join!(w.post_printer(owner, "snapshot", &body), disconnect);
    denied(reply, StatusCode::CONFLICT).await;
    assert!(w.fleet(owner).await.is_empty());
    assert!(w.status(owner).await.connections.is_empty());
}
