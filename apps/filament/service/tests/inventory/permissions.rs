use crate::support::{BASIC_RED, Service, service, standalone, workshop_client};
use reqwest::{Client, Method};
use serde_json::Value;
use serde_json::json;

#[tokio::test]
async fn bundled_monitoring_requires_an_explicit_unambiguous_proxy_decision() {
    let backend = service().await;
    let client = Client::new();
    let role = "x-prism3d-role";
    let profile = "x-prism3d-profile";
    let id = uuid::Uuid::new_v4().to_string();
    let stock = backend.url("/api/filament/spools");
    let read = || client.get(&stock);
    for request in [
        read(),
        read().header(role, "admin"),
        read().header(profile, &id),
        read().header(role, "guest").header(profile, &id),
        read().header(role, "owner").header(profile, &id),
        read().header(role, "member").header(profile, "invalid"),
        read().header(role, "guest").header(role, "guest"),
        read()
            .header(role, "admin")
            .header(profile, &id)
            .header(profile, &id),
    ] {
        assert_eq!(request.send().await.unwrap().status(), 403);
    }
    assert_eq!(
        read().header(role, "guest").send().await.unwrap().status(),
        200
    );

    let clients = backend.url("/api/filament/clients");
    let duplicate = client
        .get(clients)
        .header(role, "admin")
        .header(profile, &id)
        .header(profile, &id);
    assert_eq!(duplicate.send().await.unwrap().status(), 403);
}

#[tokio::test]
async fn visitors_browse_but_only_members_change_inventory() {
    let service = service().await;
    let guest = workshop_client("guest");
    let member = workshop_client("member");
    let stock = service.url("/api/filament/places");
    let body = json!({"kind":"shelf","name":"Studio"});
    for path in ["catalog", "spools", "places"] {
        assert_eq!(
            guest
                .get(service.url(&format!("/api/filament/{path}")))
                .send()
                .await
                .unwrap()
                .status(),
            200
        );
    }
    for attempt in [
        guest.post(&stock),
        guest.post(&stock).header("x-prism3d-role", "admin"),
        guest
            .post(&stock)
            .header("x-prism3d-profile", uuid::Uuid::new_v4().to_string()),
        guest
            .post(&stock)
            .header("x-prism3d-role", "member")
            .header("x-prism3d-role", "admin")
            .header("x-prism3d-profile", uuid::Uuid::new_v4().to_string()),
    ] {
        assert_eq!(attempt.json(&body).send().await.unwrap().status(), 403);
    }
    let count: i64 = crate::owner_sql!(
        &service.pool,
        sqlx::query_scalar("select count(*) from places where name='Studio'"),
        fetch_one
    )
    .unwrap();
    assert_eq!(count, 0);
    assert_eq!(
        member
            .post(&stock)
            .json(&body)
            .send()
            .await
            .unwrap()
            .status(),
        201
    );
}

#[tokio::test]
async fn private_stock_and_settings_are_not_cached_for_the_next_visitor() {
    let service = service().await;
    let member = workshop_client("member");
    let admin = workshop_client("admin");
    for (client, path) in [(&member, "spools"), (&admin, "clients")] {
        let response = client
            .get(service.url(&format!("/api/filament/{path}")))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), 200);
        assert_eq!(response.headers()["cache-control"], "private, no-store");
    }
}

#[tokio::test]
async fn only_admins_manage_workshop_settings() {
    let service = service().await;
    let guest = workshop_client("guest");
    let member = workshop_client("member");
    for (method, path) in [
        (Method::GET, "trusted-proxies"),
        (Method::GET, "tailscale"),
        (Method::GET, "clients"),
        (Method::POST, "spoolman/addresses"),
        (Method::PUT, "place-climate/ABC"),
    ] {
        for client in [&guest, &member] {
            let url = service.url(&format!("/api/filament/{path}"));
            assert_eq!(
                client
                    .request(method.clone(), url)
                    .send()
                    .await
                    .unwrap()
                    .status(),
                403
            );
        }
    }
}

#[tokio::test]
async fn monitoring_stock_excludes_private_purchase_and_edit_data() {
    check_monitoring(service().await, workshop_client("guest")).await;
}

#[tokio::test]
async fn standalone_monitoring_ignores_forged_admin_headers_and_hides_private_data() {
    check_monitoring(standalone().await, workshop_client("admin")).await;
}

async fn check_monitoring(service: Service, guest: Client) {
    let form = json!({"color_id":BASIC_RED,"starting_weight_grams":1000,"bought_as":"spool",
        "empty_spool_weight_grams":145, "seller":"Private merchant", "order_number":"Private order",
        "lot":"Private lot", "notes":"Private notes", "price":23.47,"currency":"USD"});
    let code = service.add(form.clone()).await;
    let run = json!({
        "place": null, "spools": [code], "temperature_celsius": 50, "hours": 8,
        "started_at": "2025-01-02T12:00:00Z", "notes": "Private drying notes"
    });
    assert_eq!(service.post("/api/filament/drying", run).await.0, 201);
    let spool = service.get(&format!("/api/filament/spools/{code}")).await;
    assert_eq!(spool["drying"][0]["notes"], "Private drying notes");
    assert_eq!(spool["lot"], "Private lot");
    assert_eq!(spool["bought_as"], "spool");
    let mut ordered = form.clone();
    ordered["on_order"] = json!(true);
    service.add(ordered).await;
    let spent = service.add(form).await;
    let at = chrono::DateTime::parse_from_rfc3339("2026-12-13T12:00:00Z")
        .unwrap()
        .to_utc();
    crate::owner_sql!(
        &service.pool,
        |time| sqlx::query(
            "update spools set archived_at = $2, remaining_weight_grams = 0 where code = $1",
        )
        .bind(spent)
        .bind(time(at)),
        execute
    )
    .unwrap();
    check_guest_responses(&service, &guest, &code).await;
    for suffix in ["details", "deleting", "link", "choices"] {
        let url = service.url(&format!("/api/filament/spools/{code}/{suffix}"));
        assert_eq!(guest.get(url).send().await.unwrap().status(), 403);
    }
}

/// The one spool an answer shows: in a group of stock, in a list, or as the answer itself.
fn listed(answer: &Value) -> &Value {
    ["/groups/0/spools/0", "/spools/0"]
        .iter()
        .find_map(|at| answer.pointer(at))
        .unwrap_or(answer)
}

async fn check_guest_responses(service: &Service, guest: &Client, code: &str) {
    let detail_path = format!("/{code}");
    for suffix in ["", "/on-order", "/used-up", &detail_path] {
        let path = format!("/api/filament/spools{suffix}");
        let full = service.get(&path).await;
        assert_eq!(listed(&full)["order_number"], "Private order", "{path}");
        let answer = guest
            .get(service.url(&path))
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap();
        let stock = answer.text().await.unwrap();
        let shown: Value = serde_json::from_str(&stock).unwrap();
        assert_eq!(listed(&shown)["starting_grams"], 1000.0, "{path}");
        assert!(listed(&shown)["order_number"].is_null(), "{path}");
        if suffix == detail_path {
            let detail = &shown;
            assert!(detail["bought_as"].is_null());
            assert!(detail["lot"].is_null());
            assert_eq!(
                detail["history"][0]["detail"],
                json!({"grams":1000.0,"remaining_grams":1000.0})
            );
        }
        assert!(!stock.contains("Private"), "{path}"); // allow-text-assert: proves private purchase and edit text is absent from a Guest's answer
        assert!(!stock.contains("23.47"), "{path}"); // allow-text-assert: proves the private price is absent from a Guest's answer
    }
}
