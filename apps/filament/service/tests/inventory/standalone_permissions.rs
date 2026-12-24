//! Direct requests to the standalone host: only its own session proves a person's identity.

use crate::support::{Service, local, public, standalone};
use reqwest::{Client, Method, RequestBuilder, Response};
use serde_json::{Value, json};

const PERMISSIONS: &str = "/api/session/permissions";
const POLICY: &str = "/api/sign-in-policy";
const PLACES: &str = "/api/filament/places";
const ADDRESSES: &str = "/api/filament/spoolman/addresses";
// Require sign-in, anonymous monitoring status, anonymous mutation status.
const GUEST_ACCESS: [(bool, u16, u16); 2] = [(false, 200, 403), (true, 401, 401)];

async fn expect(request: RequestBuilder, status: u16) -> Response {
    let response = request.send().await.expect("request");
    assert_eq!(response.status(), status, "{}", response.url());
    response
}

async fn private(request: RequestBuilder) -> Value {
    let response = expect(request, 200).await;
    assert_eq!(response.headers()["cache-control"], "private, no-store");
    response.json().await.unwrap()
}

fn forged(request: RequestBuilder, profile: &str) -> RequestBuilder {
    request
        .header("x-prism3d-role", "admin")
        .header("x-prism3d-profile", profile)
}

#[tokio::test]
async fn only_the_cookie_can_grant_access_even_with_duplicate_identity_headers() {
    let (service, person) = local::with_member().await;
    let admin = service.get(PERMISSIONS).await;
    assert_eq!(admin["role"], "admin");
    let id = admin["profile"].as_str().unwrap();
    let guest = Client::new();
    let member = person.client(0);
    let permissions = service.url(PERMISSIONS);
    let places = service.url(PLACES);
    let body = json!({"name":"Studio","kind":"shelf"});
    let check = service.url("/api/session/check");
    let admitted = expect(forged(guest.get(&check), id), 204).await;
    assert_eq!(admitted.headers()["x-prism3d-role"], "guest");
    assert!(!admitted.headers().contains_key("x-prism3d-profile"));
    let admitted = expect(forged(member.get(&check), id), 204).await;
    assert_eq!(admitted.headers()["x-prism3d-role"], "member");
    assert_eq!(
        admitted.headers()["x-prism3d-profile"],
        person.id.to_string()
    );
    assert_eq!(
        private(forged(guest.get(&permissions), id)).await,
        json!({"role":"guest"})
    );
    for request in [
        guest.post(&places),
        forged(guest.post(&places), id),
        forged(forged(guest.post(&places), id), id),
    ] {
        expect(request.json(&body), 403).await;
    }
    assert_eq!(private(guest.get(&places)).await["places"], json!([]));
    for request in [
        forged(member.get(&permissions), id),
        forged(member.get(&permissions), id)
            .header("x-prism3d-role", "owner")
            .header("x-prism3d-profile", "bad"),
    ] {
        assert_eq!(
            private(request).await,
            json!({"profile": person.id, "role":"member", "version":0, "printer_ids":null})
        );
    }
    let conflicting = forged(member.post(&places), id)
        .header("x-prism3d-role", "owner")
        .header("x-prism3d-profile", "bad");
    expect(conflicting.json(&body), 201).await;
    expect(forged(member.get(service.url(ADDRESSES)), id), 403).await;
    let stock = private(forged(guest.get(&places), id)).await;
    assert_eq!(stock["places"][0]["name"], "Studio");
}

#[tokio::test]
async fn requiring_sign_in_closes_monitoring_but_keeps_member_writes_and_admin_settings() {
    let (service, person) = local::with_member().await;
    let guest = Client::new();
    let member = person.client(0);
    let policy = service.url(POLICY);
    let addresses = service.url(ADDRESSES);
    let network = json!({"name":"Test","network":"192.0.2.1"});
    let roster = service.get("/api/people").await;
    assert_eq!(roster["people"].as_array().unwrap().len(), 2);
    let admin = roster["you"].as_str().unwrap();
    for (required, read_status, write_status) in GUEST_ACCESS {
        if required {
            local::set_required(&service, true).await;
        }
        assert_eq!(service.get(POLICY).await["required"], required);
        for path in [
            "/api/filament/catalog",
            PLACES,
            "/api/filament/spools",
            "/api/filament/events",
        ] {
            let url = service.url(path);
            expect(guest.get(&url), read_status).await;
            expect(member.get(&url), 200).await;
        }
        expect(guest.post(&addresses).json(&network), write_status).await;
        expect(member.post(&addresses).json(&network), 403).await;
        expect(member.get(&policy), 403).await;
        expect(
            member.post(&policy).json(&json!({"required": !required})),
            403,
        )
        .await;
        let own = private(member.get(service.url("/api/people"))).await;
        assert_eq!(own["you"], json!(person.id));
        assert_eq!(own["people"].as_array().unwrap().len(), 1);
        assert_eq!(own["people"][0]["id"], json!(person.id));
        assert_eq!(service.get(ADDRESSES).await["addresses"], json!([]));
    }
    for path in [
        PERMISSIONS,
        "/api/session/check",
        "/api/people",
        PLACES,
        ADDRESSES,
    ] {
        expect(forged(guest.get(service.url(path)), admin), 401).await;
    }
    let places = service.url(PLACES);
    let shelf = json!({"name":"Store","kind":"shelf"});
    expect(forged(guest.post(&places), admin).json(&shelf), 401).await;
    expect(member.post(&places).json(&shelf), 201).await;
    assert_eq!(service.post(ADDRESSES, network).await.0, 201);
    assert_eq!(service.get(ADDRESSES).await["addresses"][0]["name"], "Test");
    expect(guest.get(service.url("/api/filament/health")), 200).await;
}

#[tokio::test]
async fn malformed_and_ambiguous_sessions_never_authorize_a_write() {
    let (service, person) = local::with_member().await;
    let cookie = person.cookie(0);
    let client = Client::new();
    let url = service.url(PLACES);
    let shelf = json!({"name":"Store","kind":"shelf"});
    for (required, read_status, write_status) in GUEST_ACCESS {
        if required {
            local::set_required(&service, true).await;
        }
        let write = || client.post(&url).json(&shelf);
        for request in [
            write().header("cookie", "prism3d_session=invalid"),
            write().header("cookie", format!("{cookie}; {cookie}")),
            write()
                .header("cookie", &cookie)
                .header("cookie", person.cookie(0)),
        ] {
            expect(request, write_status).await;
        }
        let duplicate = client
            .get(&url)
            .header("cookie", format!("{cookie}; {cookie}"));
        expect(duplicate, read_status).await;
    }
    assert_eq!(service.get(PLACES).await["places"], json!([]));
    let valid = client
        .post(&url)
        .header("cookie", format!("other=1; {cookie}"));
    expect(valid.json(&shelf), 201).await;
}

async fn change(service: &Service, path: &str, grant: Value, status: u16) {
    let (actual, body) = service.send(Method::PUT, path, Some(grant)).await;
    assert_eq!(actual, status, "{body}");
}

#[tokio::test]
async fn role_changes_and_suspension_end_the_old_sessions_without_losing_the_last_admin() {
    let (service, person) = local::with_member().await;
    local::set_required(&service, true).await;
    let admin = service.get(PERMISSIONS).await;
    let owner = format!("/api/people/{}", admin["profile"].as_str().unwrap());
    let access = format!("{owner}/access");
    let suspend = json!({"version":0,"role":"suspended"});
    let demote = json!({"version":0,"role":"member","printer_ids":null});
    change(&service, &access, suspend.clone(), 409).await;
    change(&service, &access, demote, 409).await;
    assert_eq!(service.send(Method::DELETE, &owner, None).await.0, 409);
    assert_eq!(service.get(PERMISSIONS).await, admin);

    let access = format!("/api/people/{}/access", person.id);
    let promote = json!({"version":0,"role":"admin"});
    let member = person.client(0);
    let settings = service.url(ADDRESSES);
    expect(member.put(service.url(&access)).json(&promote), 403).await;
    change(&service, &access, promote, 204).await;
    change(&service, &access, suspend, 409).await;
    expect(member.get(&settings), 401).await;
    let promoted = person.client(1);
    expect(promoted.get(&settings), 200).await;
    let demote = json!({"version":1,"role":"member","printer_ids":null});
    change(&service, &access, demote, 204).await;
    expect(promoted.get(&settings), 401).await;
    let current = person.client(2);
    expect(current.get(&settings), 403).await;
    let inventory = service.url(PLACES);
    expect(current.get(&inventory), 200).await;
    change(
        &service,
        &access,
        json!({"version":2,"role":"suspended"}),
        204,
    )
    .await;
    expect(current.get(&inventory), 401).await;
    // Suspension itself denies admission even with a matching version.
    expect(person.client(3).get(&inventory), 401).await;
}

#[tokio::test]
async fn removing_the_exact_passkey_revokes_the_session_even_with_another_device() {
    let (service, person) = local::with_member().await;
    let member = person.client(0);
    let permissions = service.url(PERMISSIONS);
    assert_eq!(private(member.get(&permissions)).await["role"], "member");
    let path = service.url(&format!("/api/people/passkeys/{}", person.passkey));
    expect(member.delete(&path), 409).await;
    let spare = person.another_device(&service.host_pool).await.client(0);
    expect(spare.delete(&path), 204).await;
    assert_eq!(
        private(member.get(&permissions)).await,
        json!({"role":"guest"})
    );
    let shelf = json!({"name":"Store","kind":"shelf"});
    expect(member.post(service.url(PLACES)).json(&shelf), 403).await;
    local::set_required(&service, true).await;
    expect(member.get(service.url(PLACES)), 401).await;
    expect(member.get(&permissions), 401).await;
    expect(spare.get(service.url(PLACES)), 200).await;
}

#[tokio::test]
async fn an_authorization_outage_does_not_admit_a_guest_or_reuse_an_admin_grant() {
    let service = standalone().await;
    let shelf = json!({"name":"Store","kind":"shelf"});
    assert_eq!(service.fetch(PLACES).await.status(), 200);
    sqlx::query("alter table profiles rename to unavailable")
        .execute(&service.host_pool)
        .await
        .unwrap();
    assert_eq!(service.fetch(PLACES).await.status(), 500);
    assert_eq!(service.fetch(ADDRESSES).await.status(), 500);
    assert_eq!(service.post(PLACES, shelf.clone()).await.0, 500);
    sqlx::query("alter table unavailable rename to profiles")
        .execute(&service.host_pool)
        .await
        .unwrap();
    assert_eq!(service.get(PLACES).await["places"], json!([]));
    assert_eq!(service.post(PLACES, shelf).await.0, 201);
    local::set_required(&service, true).await;
    let reader = public::client(&service, &["places:read"]).await;
    sqlx::query("alter table sign_in_policy rename to unavailable")
        .execute(&service.host_pool)
        .await
        .unwrap();
    expect(Client::new().get(service.url(PLACES)), 500).await;
    assert_eq!(service.fetch("/api/filament/clients").await.status(), 500);
    let authorized = Client::new()
        .get(service.url("/api/filament/v1/places"))
        .bearer_auth(reader.token);
    assert!(authorized.send().await.unwrap().status().is_server_error());
}
