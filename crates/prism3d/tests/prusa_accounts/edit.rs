use reqwest::{StatusCode, header};
use serde_json::{Value, json};
use uuid::Uuid;

use super::{Account, Workshop, common, enrollment::draft};

impl Workshop {
    pub(super) async fn enrolled(&self, profile: Uuid) -> (Account, Value) {
        let account = self.connect(profile, "Home", "home").await;
        self.offer();
        let body = self.tested(profile, &account, json!([draft("Desk")])).await;
        assert_eq!(
            self.post(profile, "enroll", body).await.status(),
            StatusCode::NO_CONTENT
        );
        (account, self.fleet(profile).await.remove(0))
    }

    pub(super) async fn edit(&self, profile: Uuid, body: &Value) -> StatusCode {
        let before = self.prusa.calls();
        let response = common::client()
            .post(format!("{}/edit", self.fleet_url()))
            .header(header::COOKIE, self.cookie(profile).await)
            .header(header::ORIGIN, &self.origin)
            .json(body)
            .send()
            .await
            .unwrap();
        assert_eq!(self.prusa.calls(), before, "edit contacted Prusa");
        response.status()
    }
}

pub(super) fn edit_body(printer: &Value) -> Value {
    json!({
        "id": printer["id"], "account_id": printer["account_id"], "revision": printer["revision"],
        "name": " New name ", "location": " New location "
    })
}

#[tokio::test]
async fn edits_only_the_personal_labels_without_refreshing_the_snapshot_or_account() {
    let db = common::database().await;
    let w = Workshop::new(&db.pool).await;
    let ada = common::add_profile(&db.pool, "Ada").await;
    let (_, mut printer) = w.enrolled(ada).await;
    let account = w.only_account(ada).await;
    let mut body = edit_body(&printer);
    assert_eq!(w.edit(ada, &body).await, StatusCode::NO_CONTENT);
    printer["name"] = json!("New name");
    printer["location"] = json!("New location");
    assert_eq!(w.fleet(ada).await, [printer.clone()]);

    body["name"] = json!("é".repeat(256));
    let limit = "界".repeat(80);
    for (location, expected) in [
        (Value::Null, Value::Null),
        (json!(limit), json!(limit)),
        (json!("   "), Value::Null),
    ] {
        body["location"] = location;
        assert_eq!(w.edit(ada, &body).await, StatusCode::NO_CONTENT);
        printer["name"] = body["name"].clone();
        printer["location"] = expected;
        assert_eq!(w.fleet(ada).await, [printer.clone()]);
    }
    assert_eq!(w.only_account(ada).await, account);
}

#[tokio::test]
async fn rejects_invalid_labels_omitted_location_and_uneditable_fields() {
    let db = common::database().await;
    let w = Workshop::new(&db.pool).await;
    let ada = common::add_profile(&db.pool, "Ada").await;
    let (_, printer) = w.enrolled(ada).await;
    for (field, value) in [
        ("name", json!("  ")),
        ("name", json!("a\nb")),
        ("name", json!("x".repeat(257))),
        ("location", json!("a\tb")),
        ("location", json!("x".repeat(81))),
        ("online", json!(false)),
    ] {
        let mut body = edit_body(&printer);
        body[field] = value;
        assert_eq!(w.edit(ada, &body).await, StatusCode::UNPROCESSABLE_ENTITY);
    }
    let mut body = edit_body(&printer);
    body.as_object_mut().unwrap().remove("location");
    assert_eq!(w.edit(ada, &body).await, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(w.fleet(ada).await, [printer]);
}

#[tokio::test]
async fn requires_same_origin_and_the_owners_current_account_and_binding() {
    let db = common::database().await;
    let w = Workshop::new(&db.pool).await;
    let ada = common::add_profile(&db.pool, "Ada").await;
    let bob = common::add_profile(&db.pool, "Bob").await;
    let (_, printer) = w.enrolled(ada).await;
    let body = edit_body(&printer);
    let request = || {
        common::client()
            .post(format!("{}/edit", w.fleet_url()))
            .json(&body)
    };
    let guest = request()
        .header(header::ORIGIN, &w.origin)
        .send()
        .await
        .unwrap();
    assert_eq!(guest.status(), StatusCode::UNAUTHORIZED);
    let foreign = request()
        .header(header::COOKIE, w.cookie(ada).await)
        .header(header::ORIGIN, "https://other.invalid")
        .send()
        .await
        .unwrap();
    assert_eq!(foreign.status(), StatusCode::FORBIDDEN);
    assert_eq!(w.edit(bob, &body).await, StatusCode::CONFLICT);
    for field in ["id", "account_id", "revision"] {
        let mut stale = body.clone();
        stale[field] = json!(Uuid::new_v4());
        assert_eq!(w.edit(ada, &stale).await, StatusCode::CONFLICT);
    }
    assert_eq!(w.fleet(ada).await, [printer]);
}

#[tokio::test]
async fn a_revoked_or_not_yet_reverified_binding_cannot_be_edited() {
    let db = common::database().await;
    let w = Workshop::new(&db.pool).await;
    let ada = common::add_profile(&db.pool, "Ada").await;
    let (home, printer) = w.enrolled(ada).await;
    let mut body = edit_body(&printer);
    w.prusa.change_identity("unexpected");
    w.action(ada, "test", &home, StatusCode::CONFLICT).await;
    assert_eq!(w.edit(ada, &body).await, StatusCode::CONFLICT);

    w.prusa.change_identity("home");
    let state = w.begin(ada, home.replacement("Home")).await;
    w.callback(ada, &state, ("code", "home.again"), "connected")
        .await;
    let fresh = w.only_account(ada).await;
    body["revision"] = json!(fresh.revision);
    assert_eq!(w.edit(ada, &body).await, StatusCode::CONFLICT);
    w.action(ada, "printers", &fresh, StatusCode::OK).await;
    assert_eq!(w.fleet(ada).await[0]["name"], "Desk");
    assert_eq!(w.edit(ada, &body).await, StatusCode::NO_CONTENT);
}
