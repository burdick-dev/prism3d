use reqwest::{StatusCode, header};
use serde_json::{Value, json};
use uuid::Uuid;

use super::{API, Account, Workshop, common, fake};

pub(super) const SERIAL: &str = "CZPX0422X003XC01234";

impl Workshop {
    pub(super) async fn tested(
        &self,
        profile: Uuid,
        account: &Account,
        mut printers: Value,
    ) -> Value {
        let drafts = printers.as_array_mut().unwrap();
        let keys: Vec<_> = drafts
            .iter()
            .map(|p| json!({"id":p["id"],"organization_id":p["organization_id"]}))
            .collect();
        let response = self
            .post(profile, "test-printers", batch(account, json!(keys)))
            .await;
        assert_eq!(response.status(), StatusCode::OK);
        let results = response.json::<Value>().await.unwrap();
        for (index, printer) in drafts.iter_mut().enumerate() {
            let result = &results["results"][index];
            assert_eq!(result["status"], "passed");
            printer["proof"] = json!(result["proof"].as_str().unwrap());
        }
        batch(account, printers)
    }

    pub(super) fn fleet_url(&self) -> String {
        format!(
            "{}/api/printers/prusa-connect",
            self.url.strip_suffix(API).unwrap()
        )
    }

    pub(super) async fn fleet(&self, profile: Uuid) -> Vec<Value> {
        let before = self.prusa.calls();
        let response = common::client()
            .get(self.fleet_url())
            .header(header::COOKIE, self.cookie(profile).await)
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
        let json: Value = response.json().await.unwrap();
        for secret in [
            fake::PRIVATE,
            SERIAL,
            "provider_id",
            "hardware",
            "organization_id",
        ] {
            assert!(!json.to_string().contains(secret)); // allow-text-assert: no secret is listed
        }
        assert_eq!(self.prusa.calls(), before);
        json["printers"].as_array().unwrap().clone()
    }

    pub(super) async fn post_printer(
        &self,
        profile: Uuid,
        action: &str,
        body: &Value,
    ) -> reqwest::Response {
        common::client()
            .post(format!("{}/{action}", self.fleet_url()))
            .header(header::COOKIE, self.cookie(profile).await)
            .header(header::ORIGIN, &self.origin)
            .json(body)
            .send()
            .await
            .unwrap()
    }

    pub(super) async fn update(&self, profile: Uuid, action: &str, printer: &Value) -> StatusCode {
        self.post_printer(profile, action, &target(printer))
            .await
            .status()
    }

    pub(super) fn offer(&self) {
        self.prusa
            .offer_printers(json!({"structuredContent":{"items":[
                {"id":"a","name":"A","model":"XL","organization_id":42},
                {"id":"b","name":"B","online":true},
                {"id":"c","name":"C"},
                {"id":"d","name":"D"}
            ]}}));
        self.prusa.detail(
            "a",
            json!({"id":"a","organization_id":42,"online":true,"state":"IDLE",
            "serial_number":SERIAL,"job":fake::PRIVATE,"firmware":"fixture-build","bed_temperature_c":26.5}),
        );
        self.prusa.detail("b", json!({"id":"b","online":false}));
        self.prusa.detail(
            "c",
            json!({"id":"c","online":true,"organization_id":"wrong"}),
        );
    }
}

pub(super) fn target(printer: &Value) -> Value {
    json!({"id":printer["id"], "account_id":printer["account_id"], "revision":printer["revision"]})
}

pub(super) fn batch(account: &Account, printers: Value) -> Value {
    let mut body = account.target();
    body["printers"] = printers;
    body
}

pub(super) fn draft(name: &str) -> Value {
    json!({"id":"a","organization_id":"42","name":name,"location":" Room ","proof":""})
}

#[tokio::test]
async fn test_only_listed_printers_confirm_passing_ones_and_reject_replay() {
    let db = common::database().await;
    let w = Workshop::new(&db).await;
    let ada = common::add_profile(&db.host_pool, "Ada").await;
    let account = w.connect(ada, "Home", "home").await;
    w.offer();
    let keys = json!([{"id":"a","organization_id":"42"},{"id":"b"},{"id":"c"},{"id":"d"},{"id":"unlisted"}]);
    let reply = w.post(ada, "test-printers", batch(&account, keys)).await;
    assert_eq!(reply.status(), StatusCode::OK);
    let mut results = reply.json::<Value>().await.unwrap()["results"].take();
    assert!(
        results[0]
            .as_object_mut()
            .unwrap()
            .remove("proof")
            .unwrap()
            .is_string()
    );
    assert_eq!(
        results,
        json!([
            {"id":"a","organization_id":"42","status":"passed"},
            {"id":"b","organization_id":null,"status":"offline"},
            {"id":"c","organization_id":null,"status":"unavailable"},
            {"id":"d","organization_id":null,"status":"unavailable"},
            {"id":"unlisted","organization_id":null,"status":"unavailable"}
        ])
    );
    let details = w.prusa.calls().details;
    assert_eq!(details.len(), 4);
    assert_eq!(details[0], json!({"printer_id":"a","organization_id":42}));
    assert!(w.fleet(ada).await.is_empty());
    w.prusa.detail("b", json!({"id":"b","online":true}));
    let both = w
        .tested(ada, &account, json!([draft("A"),{"id":"b","name":"B"}]))
        .await;
    w.prusa.detail("b", json!({"id":"b","online":false}));
    assert_eq!(
        w.post(ada, "enroll", both.clone()).await.status(),
        StatusCode::CONFLICT
    );
    assert!(w.fleet(ada).await.is_empty(), "no partial write");
    w.prusa.detail("b", json!({"id":"b","online":true}));
    assert_eq!(
        w.post(ada, "enroll", both.clone()).await.status(),
        StatusCode::NO_CONTENT
    );
    assert_eq!(w.fleet(ada).await.len(), 2);
    assert_eq!(
        w.post(ada, "enroll", both).await.status(),
        StatusCode::CONFLICT
    );
    let discovery = w
        .post(ada, "printers", account.target())
        .await
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(discovery["printers"][0]["already_added"], true);
    assert!(w.only_account(ada).await.prusa_connect_verified);
}

#[tokio::test]
async fn a_remapped_printer_requires_a_fresh_review_even_with_the_same_provider_key() {
    let db = common::database().await;
    let w = Workshop::new(&db).await;
    let ada = common::add_profile(&db.host_pool, "Ada").await;
    let home = w.connect(ada, "Home", "home").await;
    w.offer();
    let reviewed = w.tested(ada, &home, json!([draft("Desk")])).await;
    let mut forged = reviewed.clone();
    forged["printers"][0]["proof"] = json!("!");
    assert_eq!(
        w.post(ada, "enroll", forged).await.status(),
        StatusCode::CONFLICT
    );
    w.prusa.detail(
        "a",
        json!({"id":"a","organization_id":42,"online":true,"serial":"CZPX0422X003XC01235"}),
    );
    assert_eq!(
        w.post(ada, "enroll", reviewed).await.status(),
        StatusCode::CONFLICT
    );
    assert!(w.fleet(ada).await.is_empty());
    let fresh = w.tested(ada, &home, json!([draft("New desk")])).await;
    assert_eq!(
        w.post(ada, "enroll", fresh).await.status(),
        StatusCode::NO_CONTENT
    );
}

#[tokio::test]
async fn same_identity_reconsent_keeps_edits_hidden_until_access_is_verified_again() {
    let db = common::database().await;
    let w = Workshop::new(&db).await;
    let ada = common::add_profile(&db.host_pool, "Ada").await;
    let home = w.connect(ada, "Home", "home").await;
    w.offer();
    let body = w.tested(ada, &home, json!([draft("Desk")])).await;
    assert_eq!(
        w.post(ada, "enroll", body).await.status(),
        StatusCode::NO_CONTENT
    );
    w.prusa.change_identity("unexpected");
    w.action(ada, "test", &home, StatusCode::CONFLICT).await;
    w.prusa.change_identity("home");
    let state = w.begin(ada, home.replacement("Home")).await;
    w.callback(ada, &state, ("code", "home.again"), "connected")
        .await;
    let fresh = w.only_account(ada).await;
    assert!(!fresh.prusa_connect_verified);
    assert!(w.fleet(ada).await.is_empty());
    w.action(ada, "printers", &fresh, StatusCode::OK).await;
    let restored = &w.fleet(ada).await[0];
    assert_eq!(restored["name"], "Desk");
    assert_eq!(restored["location"], "Room");
}

#[tokio::test]
async fn failed_enrollment_retires_lost_access_without_saving_a_partial_batch() {
    let db = common::database().await;
    let w = Workshop::new(&db).await;
    let ada = common::add_profile(&db.host_pool, "Ada").await;
    let home = w.connect(ada, "Home", "home").await;
    for duplicate_hardware in [false, true] {
        w.offer();
        let first = w.tested(ada, &home, json!([draft("Desk")])).await;
        assert_eq!(
            w.post(ada, "enroll", first).await.status(),
            StatusCode::NO_CONTENT
        );
        assert_eq!(w.fleet(ada).await.len(), 1);
        // The old printer is gone. The second selection now fails either
        // its online check or the database's hardware uniqueness check.
        w.prusa
            .detail("b", json!({"id":"b","online":true,"serial":SERIAL}));
        w.prusa
            .detail("c", json!({"id":"c","online":true,"serial":SERIAL}));
        let both = w
            .tested(
                ada,
                &home,
                json!([{"id":"b","name":"B"},{"id":"c","name":"C"}]),
            )
            .await;
        w.prusa
            .offer_printers(json!({"structuredContent":{"total":2,"items":[
                {"id":"b","name":"B"},{"id":"c","name":"C"}
            ]}}));
        w.prusa.detail(
            "c",
            json!({"id":"c","online":duplicate_hardware,"serial":SERIAL}),
        );
        assert_eq!(
            w.post(ada, "enroll", both).await.status(),
            StatusCode::CONFLICT
        );
        assert!(w.fleet(ada).await.is_empty());
    }
}

#[tokio::test]
async fn refresh_without_a_serial_updates_status_but_keeps_the_verified_hardware() {
    let db = common::database().await;
    let w = Workshop::new(&db).await;
    let ada = common::add_profile(&db.host_pool, "Ada").await;
    let home = w.connect(ada, "Home", "home").await;
    w.offer();
    let first = w.tested(ada, &home, json!([draft("Desk")])).await;
    assert_eq!(
        w.post(ada, "enroll", first).await.status(),
        StatusCode::NO_CONTENT
    );
    let printer = &w.fleet(ada).await[0];
    let hardware = || async {
        let value: sqlx::Result<Vec<u8>> = machines_query!(
            &db.pool,
            query_scalar,
            fetch_one,
            "select hardware from prusa_printers"
        );
        value
    };
    let before = hardware().await.unwrap();
    w.prusa.detail(
        "a",
        json!({"id":"a","organization_id":42,"online":true,"state":"PRINTING"}),
    );
    assert_eq!(
        w.update(ada, "refresh", printer).await,
        StatusCode::NO_CONTENT
    );
    let refreshed = &w.fleet(ada).await[0];
    assert_eq!(refreshed["state"], "PRINTING");
    assert_ne!(refreshed["checked_at"], printer["checked_at"]);
    assert_eq!(hardware().await.unwrap(), before);
}

#[tokio::test]
async fn refresh_cannot_claim_another_bindings_hardware_or_undo_lost_access() {
    let db = common::database().await;
    let w = Workshop::new(&db).await;
    let ada = common::add_profile(&db.host_pool, "Ada").await;
    let home = w.connect(ada, "Home", "home").await;
    w.offer();
    w.prusa.detail("b", json!({"id":"b","online":true}));
    w.prusa.detail("c", json!({"id":"c","online":true}));
    let all = w
        .tested(
            ada,
            &home,
            json!([draft("Desk"),{"id":"b","name":"B"},{"id":"c","name":"C"}]),
        )
        .await;
    assert_eq!(
        w.post(ada, "enroll", all).await.status(),
        StatusCode::NO_CONTENT
    );
    let fleet = w.fleet(ada).await;
    let b = fleet.iter().find(|p| p["name"] == "B").unwrap();
    // C is gone, while B now reports the serial that already belongs to Desk.
    w.prusa
        .offer_printers(json!({"structuredContent":{"total":2,"items":[
            {"id":"a","name":"A","organization_id":42},{"id":"b","name":"B"}
        ]}}));
    w.prusa
        .detail("b", json!({"id":"b","online":false,"serial":SERIAL}));
    assert_eq!(w.update(ada, "refresh", b).await, StatusCode::CONFLICT);
    let remaining = w.fleet(ada).await;
    assert_eq!(remaining.len(), 2);
    assert!(remaining.contains(b));
    assert!(remaining.iter().any(|p| p["name"] == "Desk"));
}

#[tokio::test]
async fn two_profiles_must_enroll_independently_and_cannot_target_each_others_binding() {
    let db = common::database().await;
    let w = Workshop::new(&db).await;
    let ada = common::add_profile(&db.host_pool, "Ada").await;
    let bob = common::add_profile(&db.host_pool, "Bob").await;
    let home = w.connect(ada, "Home", "one.ada").await;
    let lab = w.connect(bob, "Lab", "one.bob").await;
    w.offer();
    let body = w.tested(ada, &home, json!([draft(" Ada private ")])).await;
    assert_eq!(
        w.post(bob, "enroll", body.clone()).await.status(),
        StatusCode::CONFLICT
    );
    assert_eq!(
        w.post(ada, "enroll", body).await.status(),
        StatusCode::NO_CONTENT
    );
    let private = &w.fleet(ada).await[0];
    assert_eq!(private["name"], "Ada private");
    assert_eq!(private["location"], "Room");
    assert_eq!(private["connection"], "Home");
    assert_eq!(private["model"], "XL");
    assert_eq!(private["state"], "IDLE");
    assert!(w.fleet(bob).await.is_empty());
    let before = w.prusa.calls();
    assert_eq!(
        common::client()
            .get(w.fleet_url())
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );
    for action in ["refresh", "remove"] {
        assert_eq!(w.update(bob, action, private).await, StatusCode::CONFLICT);
    }
    assert_eq!(w.prusa.calls(), before);
    let discovery = w
        .post(bob, "printers", lab.target())
        .await
        .json::<Value>()
        .await
        .unwrap();
    assert!(discovery["printers"][0].get("already_added").is_none());
    let body = w.tested(bob, &lab, json!([draft("Bob private")])).await;
    assert_eq!(
        w.post(bob, "enroll", body).await.status(),
        StatusCode::NO_CONTENT
    );
    let other = &w.fleet(bob).await[0];
    assert_ne!(private["id"], other["id"]);
    assert_eq!(other["name"], "Bob private");
    w.action(ada, "disconnect", &home, StatusCode::NO_CONTENT)
        .await;
    assert!(w.fleet(ada).await.is_empty());
    assert_eq!(w.fleet(bob).await, std::slice::from_ref(other));
    assert_eq!(w.update(bob, "remove", other).await, StatusCode::NO_CONTENT);
    assert!(w.fleet(bob).await.is_empty());
}

#[tokio::test]
async fn refresh_reports_offline_preserves_throttled_or_partial_results_and_retires_lost_access() {
    let db = common::database().await;
    let w = Workshop::new(&db).await;
    let ada = common::add_profile(&db.host_pool, "Ada").await;
    let home = w.connect(ada, "Home", "home").await;
    w.offer();
    let body = w.tested(ada, &home, json!([draft("Desk")])).await;
    assert_eq!(
        w.post(ada, "enroll", body).await.status(),
        StatusCode::NO_CONTENT
    );
    let printer = &w.fleet(ada).await[0];
    w.prusa.detail(
        "a",
        json!({"id":"a","organization_id":42,"serial":SERIAL,"online":false}),
    );
    assert_eq!(
        w.update(ada, "refresh", printer).await,
        StatusCode::NO_CONTENT
    );
    let refreshed = w.fleet(ada).await;
    assert_eq!(refreshed[0]["online"], false);
    assert!(refreshed[0]["state"].is_null());
    w.prusa.reject_listing(StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(
        w.update(ada, "refresh", printer).await,
        StatusCode::TOO_MANY_REQUESTS
    );
    w.prusa
        .offer_printers(json!({"structuredContent":{"items":[],"total":1}}));
    assert_eq!(
        w.update(ada, "refresh", printer).await,
        StatusCode::CONFLICT
    );
    assert_eq!(w.fleet(ada).await, refreshed);
    w.prusa
        .offer_printers(json!({"structuredContent":{"items":[]}}));
    assert_eq!(
        w.update(ada, "refresh", printer).await,
        StatusCode::CONFLICT
    );
    assert_eq!(w.fleet(ada).await, refreshed, "no proof of completeness");
    w.prusa
        .offer_printers(json!({"structuredContent":{"items":[],"total":0}}));
    assert_eq!(
        w.update(ada, "refresh", printer).await,
        StatusCode::CONFLICT
    );
    assert!(w.fleet(ada).await.is_empty());
}

#[tokio::test]
async fn multiple_owned_connections_share_one_card_without_sharing_a_grant() {
    let db = common::database().await;
    let w = Workshop::new(&db).await;
    let ada = common::add_profile(&db.host_pool, "Ada").await;
    let home = w.connect(ada, "Home", "home").await;
    let shop = w.connect(ada, "Shop", "shop").await;
    w.offer();
    for account in [&home, &shop] {
        let body = w.tested(ada, account, json!([draft(&account.name)])).await;
        let result = w.post(ada, "enroll", body).await;
        assert_eq!(result.status(), StatusCode::NO_CONTENT);
        assert_eq!(w.fleet(ada).await.len(), 1);
    }
    let latest = &w.fleet(ada).await[0];
    assert_eq!(latest["name"], "Shop");
    assert_eq!(latest["account_id"], shop.id.to_string());
    assert_eq!(
        w.update(ada, "refresh", latest).await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        w.prusa.calls().listed.last(),
        Some(&format!("Bearer {}shop", fake::PRIVATE))
    );
    w.action(ada, "disconnect", &shop, StatusCode::NO_CONTENT)
        .await;
    let remaining = &w.fleet(ada).await[0];
    assert_eq!(remaining["account_id"], home.id.to_string());
    assert_eq!(remaining["name"], "Home");
    assert_eq!(w.update(ada, "refresh", latest).await, StatusCode::CONFLICT);
    sqlx::query("delete from profiles where id = $1")
        .bind(ada)
        .execute(&db.host_pool)
        .await
        .unwrap();
    assert_eq!(
        w.update(ada, "refresh", remaining).await,
        StatusCode::UNAUTHORIZED
    );
    let new_ada = common::add_profile(&db.host_pool, "Ada").await;
    assert!(w.fleet(new_ada).await.is_empty());
}

#[tokio::test]
async fn invalid_or_forged_selections_are_rejected_before_provider_calls() {
    let db = common::database().await;
    let w = Workshop::new(&db).await;
    let ada = common::add_profile(&db.host_pool, "Ada").await;
    let account = w.connect(ada, "Home", "home").await;
    let before = w.prusa.calls();
    for printers in [
        json!([]),
        json!([draft(""), draft("B")]),
        json!([draft("A"), draft("B")]),
        json!([{"id":"a","name":"A","location":"x".repeat(81),"proof":""}]),
        json!([{"id":"a","name":"A","online":true}]),
        json!([{"id":"a","name":"A","organization_id":"","proof":""}]),
    ] {
        let res = w.post(ada, "enroll", batch(&account, printers)).await;
        assert_eq!(res.status(), StatusCode::UNPROCESSABLE_ENTITY);
    }
    assert_eq!(w.prusa.calls(), before);
}

#[tokio::test]
async fn a_personal_printer_never_enters_shared_events_history_controls_or_job_accounting() {
    let db = common::database().await;
    let w = Workshop::new(&db).await;
    let ada = common::add_profile(&db.host_pool, "Ada").await;
    let account = w.connect(ada, "Studio", "home").await;
    let client = common::client();
    let url = format!("{}/api/printers", w.url.strip_suffix(API).unwrap());
    let mut stream = client.get(format!("{url}/events")).send().await.unwrap();
    assert_eq!(stream.status(), StatusCode::OK);
    assert!(stream.chunk().await.unwrap().is_some());
    w.offer();
    let body = w
        .tested(ada, &account, json!([draft("Studio private")]))
        .await;
    assert_eq!(
        w.post(ada, "enroll", body).await.status(),
        StatusCode::NO_CONTENT
    );
    let printer = &w.fleet(ada).await[0];
    assert_eq!(printer["telemetry"]["firmware"], "fixture-build");
    let id = printer["id"].as_str().unwrap();
    let public: Value = client.get(&url).send().await.unwrap().json().await.unwrap();
    assert_eq!(public, json!([]));
    let history = client
        .get(format!("{url}/{id}/history?series=bed&range=24h"))
        .send()
        .await
        .unwrap();
    assert_eq!(history.status(), StatusCode::NOT_FOUND);
    let controls = client
        .post(format!("{url}/{id}/controls"))
        .header(
            header::COOKIE,
            common::admin_cookie(&db.host_pool, w.provider).await,
        )
        .json(&json!({"control":"pause"}))
        .send()
        .await
        .unwrap();
    assert_eq!(controls.status(), StatusCode::NOT_FOUND);
    assert_no_accounting(&db.pool).await;
    // A real shared change fences the listener without a sleep or a
    // negative timeout assertion. No private event may precede it.
    let shared = Uuid::new_v4();
    machines_query!(
        &db.pool,
        execute,
        "insert into printers (id,name,address) values ($1,'Public','http://127.0.0.1')",
        shared,
    )
    .unwrap();
    let next = tokio::time::timeout(std::time::Duration::from_secs(4), whole_events(&mut stream))
        .await
        .unwrap();
    let event = std::str::from_utf8(&next).unwrap();
    let told = event_payloads(event);
    let [printer] = &told[..] else {
        panic!("expected one event, found {event}");
    };
    assert_eq!(
        (&printer["id"], &printer["name"]),
        (&json!(shared), &json!("Public"))
    );
    assert!(!event.contains("Studio private") && !event.contains(id)); // allow-text-assert: the name is absent
    assert!(!event.contains("fixture-build")); // allow-text-assert: its firmware is absent
}

/// What a stream sends next, read until a blank line ends its last event, since one read may
/// stop part-way through an event.
async fn whole_events(stream: &mut reqwest::Response) -> Vec<u8> {
    let mut sent = Vec::new();
    while !sent.ends_with(b"\n\n") {
        let chunk = stream.chunk().await.unwrap();
        sent.extend_from_slice(&chunk.expect("the stream stays open"));
    }
    sent
}

/// The JSON payload of every event in what a stream sent.
fn event_payloads(sent: &str) -> Vec<Value> {
    sent.lines()
        .filter_map(|line| line.strip_prefix("data: "))
        .map(|data| serde_json::from_str(data).expect("event payload JSON"))
        .collect()
}

async fn assert_no_accounting(pool: &printer_service::database::Pool) {
    let counts: (i64, i64) = machines_query!(
        pool,
        query_as,
        fetch_one,
        "select (select count(*) from jobs), (select count(*) from job_events)"
    )
    .unwrap();
    assert_eq!(counts, (0, 0));
}

#[tokio::test]
async fn detail_throttling_stops_the_batch_and_an_outage_does_not_erase_a_binding() {
    let db = common::database().await;
    let w = Workshop::new(&db).await;
    let ada = common::add_profile(&db.host_pool, "Ada").await;
    let home = w.connect(ada, "Home", "home").await;
    w.offer();
    let keys = json!([{"id":"a","organization_id":"42"},{"id":"b"}]);
    for (failure, expected) in [
        (StatusCode::TOO_MANY_REQUESTS, StatusCode::TOO_MANY_REQUESTS),
        (StatusCode::UNAUTHORIZED, StatusCode::BAD_GATEWAY),
    ] {
        let before = w.prusa.calls().details.len();
        w.prusa.reject_detail(failure);
        let reply = w
            .post(ada, "test-printers", batch(&home, keys.clone()))
            .await;
        assert_eq!(reply.status(), expected);
        assert_eq!(w.prusa.calls().details.len(), before + 1);
        assert!(!reply.text().await.unwrap().contains(fake::PRIVATE));
    }
    let body = w.tested(ada, &home, json!([draft("Desk")])).await;
    assert_eq!(
        w.post(ada, "enroll", body).await.status(),
        StatusCode::NO_CONTENT
    );
    let saved = w.fleet(ada).await;
    w.prusa.reject_detail(StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(
        w.update(ada, "refresh", &saved[0]).await,
        StatusCode::BAD_GATEWAY
    );
    assert_eq!(w.fleet(ada).await, saved);
    // A different verified serial at a reused provider ID is a new machine.
    w.prusa.detail(
        "a",
        json!({"id":"a","organization_id":42,"online":true,"serial":"CZPX0422X003XC01235"}),
    );
    assert_eq!(
        w.update(ada, "refresh", &saved[0]).await,
        StatusCode::CONFLICT
    );
    assert!(w.fleet(ada).await.is_empty());
}

#[tokio::test]
async fn verified_hardware_links_both_ways_without_sharing_the_cloud_binding() {
    let db = common::database().await;
    let w = Workshop::new(&db).await;
    let ada = common::add_profile(&db.host_pool, "Ada").await;
    let account = w.connect(ada, "Studio", "home").await;
    w.offer();
    let local = save_desk(&db.pool).await;
    let body = w.tested(ada, &account, json!([draft("Desk")])).await;
    assert_eq!(
        w.post(ada, "enroll", body.clone()).await.status(),
        StatusCode::NO_CONTENT
    );
    assert_eq!(w.fleet(ada).await.len(), 1);
    assert!(w.fleet(ada).await[0].get("local_id").is_none());
    machines_query!(
        &db.pool, execute,
        "update printers set prusa_hardware = (select hardware from prusa_printers where profile_id = $1)
         where id = $2",
        ada, local,
    ).unwrap();
    let linked = w.fleet(ada).await;
    assert_eq!(linked.len(), 1);
    assert_eq!(linked[0]["local_id"], local.to_string());
    assert!(linked[0]["local_revision"].is_string());
    let bob = common::add_profile(&db.host_pool, "Bob").await;
    assert!(w.fleet(bob).await.is_empty());
    w.action(ada, "disconnect", &account, StatusCode::NO_CONTENT)
        .await;
    let new = w.connect(ada, "New", "other").await;
    let test = batch(&new, json!([{"id":"a","organization_id":"42"}]));
    let result: Value = w
        .post(ada, "test-printers", test)
        .await
        .json()
        .await
        .unwrap();
    let result = &result["results"][0];
    assert_eq!(result["status"], "passed");
    assert_eq!(result["local_id"], local.to_string());
    assert_eq!(result["local_name"], "Desk");
    let mut selected = draft("Other name");
    selected["proof"] = result["proof"].clone();
    // A proof by itself is not consent to associate this workshop printer.
    for candidate in [Value::Null, json!(Uuid::new_v4())] {
        selected["local_id"] = candidate;
        let body = batch(&new, json!([selected]));
        assert_eq!(
            w.post(ada, "enroll", body).await.status(),
            StatusCode::CONFLICT
        );
    }
    selected["local_id"] = json!(local);
    let body = batch(&new, json!([selected]));
    assert_eq!(
        w.post(ada, "enroll", body).await.status(),
        StatusCode::NO_CONTENT
    );
    let linked = w.fleet(ada).await;
    assert_eq!(linked[0]["local_id"], local.to_string());
    assert_eq!(linked[0]["name"], "Other name");
    let row: (Uuid, String, String) = machines_query!(
        &db.pool,
        query_as,
        fetch_one,
        "select id,name,protocol from printers"
    )
    .unwrap();
    assert_eq!(row, (local, "Desk".into(), "prusalink".into()));
    machines_query!(
        &db.pool,
        execute,
        "update printers set prusa_hardware = null where id = $1",
        local
    )
    .unwrap();
    let separate = w.fleet(ada).await;
    assert_eq!(separate[0]["id"], linked[0]["id"]);
    assert!(separate[0].get("local_id").is_none());
    assert_no_accounting(&db.pool).await;
}

async fn save_desk(pool: &printer_service::database::Pool) -> Uuid {
    let local = Uuid::new_v4();
    machines_query!(
        pool,
        execute,
        "insert into printers (id,name,address,protocol,serial)
        values ($1,'Desk','http://127.0.0.1','prusalink',$2)",
        local,
        SERIAL,
    )
    .unwrap();
    local
}

#[tokio::test]
async fn replacement_and_revocation_cannot_inherit_a_snapshot_or_restore_an_inflight_enrollment() {
    let db = common::database().await;
    let w = Workshop::new(&db).await;
    let ada = common::add_profile(&db.host_pool, "Ada").await;
    let account = w.connect(ada, "Home", "one").await;
    w.offer();
    let body = w.tested(ada, &account, json!([draft("Old")])).await;
    assert_eq!(
        w.post(ada, "enroll", body).await.status(),
        StatusCode::NO_CONTENT
    );
    let state = w.begin(ada, account.replacement("Another")).await;
    w.callback(ada, &state, ("code", "two"), "connected").await;
    assert!(w.fleet(ada).await.is_empty());
    let other = w.only_account(ada).await;
    let body = w.tested(ada, &other, json!([draft("New")])).await;
    assert_eq!(
        w.post(ada, "enroll", body).await.status(),
        StatusCode::NO_CONTENT
    );
    w.prusa.change_identity("unexpected");
    w.action(ada, "test", &other, StatusCode::CONFLICT).await;
    assert!(w.fleet(ada).await.is_empty());
    let current = w.connect(ada, "Fresh", "another").await;
    let late = w.tested(ada, &current, json!([draft("Late")])).await;
    let before = w.prusa.calls().details;
    w.prusa.pause_next_listing();
    let saving = w.post(ada, "enroll", late);
    let remove = async {
        tokio::time::timeout(
            std::time::Duration::from_secs(4),
            w.prusa.waiting.notified(),
        )
        .await
        .unwrap();
        w.action(ada, "disconnect", &current, StatusCode::NO_CONTENT)
            .await;
        w.prusa.resume.notify_one();
    };
    let (reply, ()) = tokio::join!(saving, remove);
    assert_eq!(reply.status(), StatusCode::CONFLICT);
    assert_eq!(w.prusa.calls().details, before);
    assert!(w.fleet(ada).await.is_empty());
}
