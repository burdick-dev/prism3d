//! Camera authorization uses the real workshop session and personal grant.
//! Exercise media only with denied targets; never connect to a LAN camera.

use reqwest::{StatusCode, header};
use serde_json::{Value, json};
use tokio_tungstenite::tungstenite::{Error, client::IntoClientRequest};
use uuid::Uuid;

use super::{Workshop, common, edit::edit_body, enrollment::draft};

const ADDRESS: &str = "192.168.40.20";

fn camera_edit(printer: &Value, target: Value) -> Value {
    let mut body = edit_body(printer);
    body["buddy_camera"] = target;
    body
}

impl Workshop {
    pub(super) async fn admin(&self, name: &str) -> Uuid {
        let profile = common::add_profile(&self.pool, name).await;
        sqlx::query("update profiles set workshop_role = 'admin' where id = $1")
            .bind(profile)
            .execute(&self.pool)
            .await
            .unwrap();
        profile
    }

    pub(super) async fn save_camera(&self, profile: Uuid, printer: &Value, ip: &str) -> Value {
        let body = camera_edit(printer, json!(ip));
        assert_eq!(self.edit(profile, &body).await, StatusCode::NO_CONTENT);
        let saved = self.fleet(profile).await.remove(0);
        assert_eq!(saved["id"], printer["id"]);
        assert_eq!(saved["checked_at"], printer["checked_at"]);
        assert_eq!(saved["telemetry"], printer["telemetry"]);
        assert_eq!(saved["can_manage_camera"], true);
        let id: Uuid = saved["camera"]["id"].as_str().unwrap().parse().unwrap();
        assert!(!id.is_nil());
        assert_ne!(saved["camera"]["id"], printer["camera"]["id"]);
        assert_eq!(
            saved["camera"],
            json!({"kind":"rtsp","shown":format!("rtsp://{ip}/live"),"id":id})
        );
        saved
    }

    async fn denied_snapshot(&self, profile: Option<Uuid>, printer: &Value, expected: StatusCode) {
        let before = self.prusa.calls();
        let url = format!(
            "{}/{}/camera/{}/snapshot",
            self.fleet_url(),
            printer["id"].as_str().unwrap(),
            printer["camera"]["id"].as_str().unwrap()
        );
        let mut request = common::client()
            .get(url)
            .header(header::ORIGIN, &self.origin);
        if let Some(profile) = profile {
            request = request.header(header::COOKIE, self.cookie(profile).await);
        }
        let reply = request.send().await.unwrap();
        assert_eq!(reply.status(), expected);
        assert_eq!(reply.headers()[header::CACHE_CONTROL], "no-store");
        assert!(!reply.text().await.unwrap().contains("rtsp://")); // allow-text-assert: no address is told
        assert_eq!(self.prusa.calls(), before);
    }
}

#[tokio::test]
async fn a_camera_is_private_even_from_an_admin_with_the_same_printer_and_account_name() {
    let db = common::database().await;
    let w = Workshop::new(&db.pool).await;
    let ada = w.admin("Ada").await;
    let bob = w.admin("Bob").await;
    let (_, desk) = w.enrolled(ada).await;
    let (_, other) = w.enrolled(bob).await;
    assert_eq!(desk["can_manage_camera"], true);
    assert!(desk.get("camera").is_none());
    let saved = w.save_camera(ada, &desk, ADDRESS).await;
    assert_eq!(w.fleet(bob).await, std::slice::from_ref(&other));
    assert_eq!(
        w.edit(bob, &camera_edit(&saved, Value::Null)).await,
        StatusCode::CONFLICT
    );
    w.denied_snapshot(None, &saved, StatusCode::UNAUTHORIZED)
        .await;
    w.denied_snapshot(Some(bob), &saved, StatusCode::NOT_FOUND)
        .await;
    let mut mixed = w.save_camera(bob, &other, "10.2.3.4").await;
    mixed["camera"] = saved["camera"].clone();
    w.denied_snapshot(Some(bob), &mixed, StatusCode::NOT_FOUND)
        .await;
    assert_eq!(w.fleet(ada).await, [saved]);
}

#[tokio::test]
async fn the_real_websocket_route_rejects_foreign_origins_guests_and_other_admins() {
    let db = common::database().await;
    let w = Workshop::new(&db.pool).await;
    let owner = w.admin("Ada").await;
    let other = w.admin("Bob").await;
    let (_, printer) = w.enrolled(owner).await;
    let saved = w.save_camera(owner, &printer, ADDRESS).await;
    let url = format!(
        "{}/{}/camera/{}/stream",
        w.fleet_url().replacen("http://", "ws://", 1),
        saved["id"].as_str().unwrap(),
        saved["camera"]["id"].as_str().unwrap()
    );
    let before = w.prusa.calls();
    for (origin, profile, expected) in [
        (
            "https://elsewhere.example",
            Some(owner),
            StatusCode::FORBIDDEN,
        ),
        (w.origin.as_str(), None, StatusCode::UNAUTHORIZED),
        (w.origin.as_str(), Some(other), StatusCode::NOT_FOUND),
    ] {
        let mut request = url.as_str().into_client_request().unwrap();
        request
            .headers_mut()
            .insert(header::ORIGIN, origin.parse().unwrap());
        if let Some(profile) = profile {
            request
                .headers_mut()
                .insert(header::COOKIE, w.cookie(profile).await.parse().unwrap());
        }
        let Err(Error::Http(response)) = tokio_tungstenite::connect_async(request).await else {
            panic!("expected the private camera to refuse the upgrade");
        };
        assert_eq!(response.status(), expected);
        assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    }
    assert_eq!(w.prusa.calls(), before);
}

#[tokio::test]
async fn members_can_edit_their_labels_but_cannot_read_set_or_forget_the_camera() {
    let db = common::database().await;
    let w = Workshop::new(&db.pool).await;
    let ada = w.admin("Ada").await;
    let (_, desk) = w.enrolled(ada).await;
    let saved = w.save_camera(ada, &desk, ADDRESS).await;
    sqlx::query("update profiles set workshop_role = 'member' where id = $1")
        .bind(ada)
        .execute(&db.pool)
        .await
        .unwrap();
    let restricted = w.fleet(ada).await.remove(0);
    assert_eq!(restricted["can_manage_camera"], false);
    assert!(restricted.get("camera").is_none());
    assert!(!restricted.to_string().contains(ADDRESS)); // allow-text-assert: the address is absent
    for target in [Value::Null, json!("10.2.3.4")] {
        let mut body = camera_edit(&saved, target);
        body["name"] = json!("Not saved");
        assert_eq!(w.edit(ada, &body).await, StatusCode::FORBIDDEN);
    }
    assert_eq!(w.fleet(ada).await, [restricted]);
    w.denied_snapshot(Some(ada), &saved, StatusCode::FORBIDDEN)
        .await;
    let mut labels = edit_body(&saved);
    labels["name"] = json!("Still mine");
    assert_eq!(w.edit(ada, &labels).await, StatusCode::NO_CONTENT);
    assert_eq!(w.fleet(ada).await[0]["name"], "Still mine");

    sqlx::query(
        "update profiles set workshop_role = 'admin', access_version = access_version + 1
                 where id = $1",
    )
    .bind(ada)
    .execute(&db.pool)
    .await
    .unwrap();
    assert_eq!(
        w.edit(ada, &camera_edit(&saved, Value::Null)).await,
        StatusCode::UNAUTHORIZED
    );
    w.denied_snapshot(Some(ada), &saved, StatusCode::UNAUTHORIZED)
        .await;
}

#[tokio::test]
async fn malformed_non_private_and_noncanonical_targets_never_replace_a_camera() {
    let db = common::database().await;
    let w = Workshop::new(&db.pool).await;
    let ada = w.admin("Ada").await;
    let (_, desk) = w.enrolled(ada).await;
    let saved = w.save_camera(ada, &desk, ADDRESS).await;
    for target in [
        "",
        " ",
        "camera.local",
        "rtsp://10.0.0.1/live",
        "10.0.0.1:554",
        "10.0.0.1/live",
        "name:pass@10.0.0.1",
        "10.0.0.1?query",
        "10.0.0.1#fragment",
        "10.0.0.1 ",
        " 10.0.0.1",
        "10.0.0.01",
        "10.1",
        "167772161",
        "0x0a000001",
        "10.0.0.256",
        "::ffff:10.0.0.1",
        "fd00::1",
        "127.0.0.1",
        "0.0.0.0",
        "169.254.1.1",
        "100.64.0.1",
        "172.15.255.255",
        "172.32.0.1",
        "192.169.1.1",
        "8.8.8.8",
    ] {
        assert_eq!(
            w.edit(ada, &camera_edit(&desk, json!(target))).await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{target}"
        );
    }
    for target in [json!(true), json!(10), json!({"ip":ADDRESS})] {
        assert_eq!(
            w.edit(ada, &camera_edit(&desk, target)).await,
            StatusCode::UNPROCESSABLE_ENTITY
        );
    }
    assert_eq!(w.fleet(ada).await, [saved]);
}

#[tokio::test]
async fn only_explicit_camera_changes_rotate_or_forget_the_media_id() {
    let db = common::database().await;
    let w = Workshop::new(&db.pool).await;
    let ada = w.admin("Ada").await;
    let (_, desk) = w.enrolled(ada).await;
    let saved = w.save_camera(ada, &desk, "172.16.0.1").await;
    let mut labels = edit_body(&saved);
    labels["name"] = json!("Renamed");
    assert_eq!(w.edit(ada, &labels).await, StatusCode::NO_CONTENT);
    assert_eq!(
        w.update(ada, "refresh", &saved).await,
        StatusCode::NO_CONTENT
    );
    let current = w.fleet(ada).await.remove(0);
    assert_eq!(current["camera"], saved["camera"]);
    let repeated = w.save_camera(ada, &current, "172.16.0.1").await;
    w.denied_snapshot(Some(ada), &saved, StatusCode::NOT_FOUND)
        .await;
    let changed = w.save_camera(ada, &repeated, "172.31.255.1").await;
    w.denied_snapshot(Some(ada), &repeated, StatusCode::NOT_FOUND)
        .await;
    assert_eq!(
        w.edit(ada, &camera_edit(&changed, Value::Null)).await,
        StatusCode::NO_CONTENT
    );
    assert!(w.fleet(ada).await[0].get("camera").is_none());
    w.denied_snapshot(Some(ada), &changed, StatusCode::NOT_FOUND)
        .await;
}

#[tokio::test]
async fn reconsent_restores_labels_but_not_the_camera_and_revocation_ends_access() {
    let db = common::database().await;
    let w = Workshop::new(&db.pool).await;
    let ada = w.admin("Ada").await;
    let (home, desk) = w.enrolled(ada).await;
    let saved = w.save_camera(ada, &desk, ADDRESS).await;
    let state = w.begin(ada, home.replacement("Home")).await;
    w.callback(ada, &state, ("code", "home.again"), "connected")
        .await;
    let fresh = w.only_account(ada).await;
    let mut body = camera_edit(&saved, json!(ADDRESS));
    assert_eq!(w.edit(ada, &body).await, StatusCode::CONFLICT);
    body["revision"] = json!(fresh.revision);
    assert_eq!(w.edit(ada, &body).await, StatusCode::CONFLICT);
    w.action(ada, "printers", &fresh, StatusCode::OK).await;
    let current = w.fleet(ada).await.remove(0);
    assert_eq!(current["id"], saved["id"]);
    assert_eq!(current["name"], saved["name"]);
    assert!(current.get("camera").is_none());
    w.denied_snapshot(Some(ada), &saved, StatusCode::NOT_FOUND)
        .await;

    let replacement = w.save_camera(ada, &current, ADDRESS).await;
    w.prusa.change_identity("unexpected");
    w.action(ada, "test", &fresh, StatusCode::CONFLICT).await;
    assert!(w.fleet(ada).await.is_empty());
    assert_eq!(w.edit(ada, &body).await, StatusCode::CONFLICT);
    w.denied_snapshot(Some(ada), &replacement, StatusCode::NOT_FOUND)
        .await;
}

#[tokio::test]
async fn a_lost_binding_does_not_pass_its_camera_to_the_next_enrollment() {
    let db = common::database().await;
    let w = Workshop::new(&db.pool).await;
    let ada = w.admin("Ada").await;
    let (home, desk) = w.enrolled(ada).await;
    let saved = w.save_camera(ada, &desk, ADDRESS).await;
    w.prusa
        .offer_printers(json!({"structuredContent":{"items":[],"total":0}}));
    assert_eq!(w.update(ada, "refresh", &saved).await, StatusCode::CONFLICT);
    assert!(w.fleet(ada).await.is_empty());
    w.offer();
    let body = w.tested(ada, &home, json!([draft("New name")])).await;
    assert_eq!(
        w.post(ada, "enroll", body).await.status(),
        StatusCode::NO_CONTENT
    );
    let current = w.fleet(ada).await.remove(0);
    assert_eq!(current["name"], saved["name"]);
    assert_ne!(current["id"], saved["id"]);
    assert!(current.get("camera").is_none());
    w.denied_snapshot(Some(ada), &saved, StatusCode::NOT_FOUND)
        .await;
    let replacement = w.save_camera(ada, &current, ADDRESS).await;
    w.action(ada, "disconnect", &home, StatusCode::NO_CONTENT)
        .await;
    w.denied_snapshot(Some(ada), &replacement, StatusCode::NOT_FOUND)
        .await;
}
