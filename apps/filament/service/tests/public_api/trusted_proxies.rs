//! The proxies Settings trusts to pass on a caller's address (#123 step 6, ADR 0025): the list,
//! which never overlaps itself or the Spoolman allowlist, and the address the Spoolman-compatible
//! API and the public API read through it.

use crate::support;

use filament_service::Database;
use reqwest::Method;
use serde_json::Value;
use serde_json::json;
use support::Service;
use support::public;
use support::service;

const PROXIES: &str = "/api/filament/trusted-proxies";
const ADDRESSES: &str = "/api/filament/spoolman/addresses";
const SPOOLS: &str = "/spoolman/api/v1/spool";

/// A request to a settings route, as the bundled proxy passes it on from `from`.
async fn settings(
    service: &Service,
    method: Method,
    path: &str,
    body: Option<Value>,
    from: &str,
) -> (u16, Value) {
    let mut request = support::workshop_client("admin")
        .request(method, service.url(path))
        .header("x-prism3d-client-address", from);
    if let Some(body) = body {
        request = request.json(&body);
    }
    let response = request.send().await.expect("request");
    let status = response.status().as_u16();
    (status, response.json().await.unwrap_or(Value::Null))
}

async fn trust(service: &Service, network: &str, name: &str) -> (u16, Value) {
    let body = json!({ "network": network, "name": name });
    settings(service, Method::POST, PROXIES, Some(body), "192.168.1.20").await
}

async fn allow(service: &Service, network: &str, name: &str) -> (u16, Value) {
    let body = json!({ "network": network, "name": name });
    settings(service, Method::POST, ADDRESSES, Some(body), "192.168.1.20").await
}

/// Whether the Spoolman-compatible API admits a request the bundled proxy saw come from `peer`,
/// carrying `forwarded` as its `X-Forwarded-For`.
async fn admitted(service: &Service, peer: &str, forwarded: Option<&str>) -> bool {
    let mut request = reqwest::Client::new()
        .get(service.url(SPOOLS))
        .header("x-prism3d-client-address", peer)
        // What a caller sends itself is never read.
        .header("x-forwarded-for", "192.168.1.42");
    if let Some(forwarded) = forwarded {
        request = request.header("x-prism3d-forwarded-for", forwarded);
    }
    let status = request.send().await.expect("request").status().as_u16();
    match status {
        200 => true,
        403 => false,
        other => panic!("{peer} {forwarded:?} was answered {other}"),
    }
}

#[tokio::test]
async fn the_list_starts_empty_and_shows_where_this_request_came_from() {
    let service = service().await;
    let (status, listed) = settings(&service, Method::GET, PROXIES, None, "172.18.0.1").await;
    assert_eq!(status, 200, "{listed}");
    assert_eq!(listed, json!({ "proxies": [], "seen_from": "172.18.0.1" }));

    let (status, added) = trust(&service, " 192.168.1.5 ", " Caddy on the NAS ").await;
    assert_eq!(status, 201, "{added}");
    assert_eq!(added["network"], "192.168.1.5");
    assert_eq!(added["name"], "Caddy on the NAS");
    assert_eq!(added["last_forwarded_at"], Value::Null);
    let (_, range) = trust(&service, "fd7a:115c:a1e0::/48", "Tailnet").await;
    assert_eq!(range["network"], "fd7a:115c:a1e0::/48");

    let (_, listed) = settings(&service, Method::GET, PROXIES, None, "::ffff:172.18.0.1").await;
    let names: Vec<&str> = listed["proxies"]
        .as_array()
        .expect("proxies")
        .iter()
        .map(|proxy| proxy["name"].as_str().expect("name"))
        .collect();
    assert_eq!(names, ["Caddy on the NAS", "Tailnet"]);
    assert_eq!(listed["seen_from"], "172.18.0.1");

    let path = format!("{PROXIES}/{}", added["id"].as_str().expect("id"));
    let (status, _) = settings(&service, Method::DELETE, &path, None, "172.18.0.1").await;
    assert_eq!(status, 204);
    let (status, _) = settings(&service, Method::DELETE, &path, None, "172.18.0.1").await;
    assert_eq!(status, 404);
}

#[tokio::test]
async fn a_proxy_that_is_not_an_address_or_has_no_name_is_refused() {
    let service = service().await;
    let (status, body) = trust(&service, "nas.local", "Caddy").await;
    assert_eq!(status, 422, "{body}");
    let (status, body) = trust(&service, "192.168.1.5", "  ").await;
    assert_eq!(status, 422, "{body}");
    let (status, body) = trust(&service, "  ", "Caddy").await;
    assert_eq!(status, 422, "{body}");
}

#[tokio::test]
async fn a_proxy_overlapping_another_or_an_allowed_address_is_refused_and_named() {
    let service = service().await;
    trust(&service, "192.168.1.0/29", "Proxies").await;
    let (status, body) = trust(&service, "192.168.1.5", "Caddy").await;
    assert_eq!(status, 409, "{body}");
    assert_eq!(body["code"], "trusted_proxy_overlap");
    assert_eq!(
        body["overlap"],
        json!({
            "name": "Proxies",
            "network": "192.168.1.0/29",
            "requested_network": "192.168.1.5",
            "covers": true,
        })
    );

    allow(&service, "192.168.1.42", "Voron 2.4 · Moonraker").await;
    let (status, body) = trust(&service, "192.168.1.32/27", "Home network").await;
    assert_eq!(status, 409, "{body}");
    assert_eq!(body["code"], "spoolman_address_overlap");
    assert_eq!(
        body["overlap"],
        json!({
            "name": "Voron 2.4 · Moonraker",
            "network": "192.168.1.42",
            "requested_network": "192.168.1.32/27",
            "covers": false,
        })
    );

    let (status, body) = allow(&service, "192.168.1.0/24", "Everything").await;
    assert_eq!(status, 409, "{body}");
    let (status, body) = allow(&service, "192.168.1.4", "Printer").await;
    assert_eq!(status, 409, "{body}");
    assert_eq!(body["code"], "trusted_proxy_overlap");
    assert_eq!(
        body["overlap"],
        json!({
            "name": "Proxies",
            "network": "192.168.1.0/29",
            "requested_network": "192.168.1.4",
            "covers": true,
        })
    );
}

#[tokio::test]
async fn the_spoolman_api_reads_the_caller_past_a_trusted_proxy_only() {
    let service = service().await;
    allow(&service, "100.101.2.3", "voron").await;

    // Untrusted, the proxy is the caller, and what it forwards is ignored.
    assert!(!admitted(&service, "192.168.1.5", Some("100.101.2.3")).await);

    let (_, proxy) = trust(&service, "192.168.1.5", "Caddy on the NAS").await;
    assert!(admitted(&service, "192.168.1.5", Some("100.101.2.3")).await);
    // Only the hop the trusted proxy added counts, not one the caller wrote ahead of it.
    assert!(!admitted(&service, "192.168.1.5", Some("100.101.2.3, 203.0.113.9")).await);
    assert!(admitted(&service, "192.168.1.5", Some("203.0.113.9, 100.101.2.3")).await);
    // A hop that can't be read admits nobody, and another peer's forwarding is not read.
    assert!(!admitted(&service, "192.168.1.5", Some("unknown")).await);
    assert!(!admitted(&service, "192.168.1.43", Some("100.101.2.3")).await);
    // A trusted proxy that forwards nothing is itself the caller.
    assert!(!admitted(&service, "192.168.1.5", None).await);

    let (_, listed) = settings(&service, Method::GET, PROXIES, None, "172.18.0.1").await;
    assert_eq!(listed["proxies"][0]["id"], proxy["id"]);
    assert!(
        listed["proxies"][0]["last_forwarded_at"].is_string(),
        "{listed}"
    );
}

#[tokio::test]
async fn a_public_api_client_shows_where_it_last_called_from() {
    let service = service().await;
    trust(&service, "192.168.1.5", "Caddy on the NAS").await;
    let client = public::client(&service, &["spools:read"]).await;

    let response = reqwest::Client::new()
        .get(service.url(&format!("{}/spools", public::PREFIX)))
        .bearer_auth(&client.token)
        .header("x-prism3d-client-address", "192.168.1.5")
        .header("x-prism3d-forwarded-for", "100.70.12.9")
        .send()
        .await
        .expect("request");
    assert_eq!(response.status().as_u16(), 200);

    let statement = match &service.pool {
        Database::Postgres(_) => {
            "select host(last_address), last_request_at is not null from api_clients where id = $1"
        }
        Database::Sqlite(_) => {
            "select last_address, last_request_at is not null from api_clients where id = $1"
        }
    };
    let (last_address, called): (Option<String>, bool) = crate::owner_sql!(
        &service.pool,
        sqlx::query_as(statement).bind(uuid::Uuid::parse_str(&client.id).expect("id")),
        fetch_one
    )
    .expect("client");
    assert_eq!(last_address.as_deref(), Some("100.70.12.9"));
    assert!(called);
}

#[tokio::test]
async fn a_public_api_request_is_served_when_its_caller_cannot_be_noted() {
    let service = service().await;
    let client = public::client(&service, &["spools:read"]).await;
    // Without the table the address walk reads, noting the caller fails after the token passed.
    crate::owner_sql!(
        &service.pool,
        sqlx::query("alter table trusted_proxies rename to trusted_proxies_gone"),
        execute
    )
    .expect("rename");

    let response = reqwest::Client::new()
        .get(service.url(&format!("{}/spools", public::PREFIX)))
        .bearer_auth(&client.token)
        .header("x-prism3d-client-address", "192.168.1.5")
        .send()
        .await
        .expect("request");
    assert_eq!(response.status().as_u16(), 200);

    let called: bool = crate::owner_sql!(
        &service.pool,
        sqlx::query_scalar("select last_request_at is not null from api_clients where id = $1")
            .bind(uuid::Uuid::parse_str(&client.id).expect("id")),
        fetch_one
    )
    .expect("client");
    assert!(!called);
}

/// Asks Settings to trust `tailscale serve`.
async fn trust_tailscale_serve(service: &Service) -> (u16, Value) {
    let path = format!("{PROXIES}/tailscale-serve");
    settings(service, Method::POST, &path, None, "192.168.1.20").await
}

/// The trusted proxies' addresses, oldest first.
async fn trusted(service: &Service) -> Vec<String> {
    let (_, body) = settings(service, Method::GET, PROXIES, None, "192.168.1.20").await;
    body["proxies"]
        .as_array()
        .expect("proxies")
        .iter()
        .map(|proxy| proxy["network"].as_str().expect("network").to_string())
        .collect()
}

#[tokio::test]
async fn trusting_tailscale_serve_adds_both_loopback_addresses_once() {
    let service = service().await;
    let (status, body) = trust_tailscale_serve(&service).await;
    assert_eq!(status, 201);
    let names: Vec<&str> = body["proxies"]
        .as_array()
        .expect("proxies")
        .iter()
        .map(|proxy| proxy["name"].as_str().expect("name"))
        .collect();
    assert_eq!(names, ["Tailscale serve", "Tailscale serve"]);
    assert_eq!(trusted(&service).await, ["127.0.0.1", "::1"]);

    // Asking again adds nothing, and neither does an address already inside a trusted range.
    let (status, body) = trust_tailscale_serve(&service).await;
    assert_eq!((status, body["proxies"].clone()), (201, json!([])));
    assert_eq!(trusted(&service).await, ["127.0.0.1", "::1"]);

    // `tailscale serve` in the shared network connects from loopback with the device's address.
    allow(&service, "100.70.12.9", "Voron on the tailnet").await;
    assert!(admitted(&service, "127.0.0.1", Some("100.70.12.9")).await);
    assert!(admitted(&service, "::1", Some("100.70.12.9")).await);
}

#[tokio::test]
async fn trusting_tailscale_serve_adds_neither_address_when_one_is_on_the_allowlist() {
    let service = service().await;
    allow(&service, "::1", "Moonraker on this host").await;
    let (status, body) = trust_tailscale_serve(&service).await;
    assert_eq!(status, 409);
    assert_eq!(body["code"], "spoolman_address_overlap");
    assert_eq!(
        body["overlap"],
        json!({
            "name": "Moonraker on this host",
            "network": "::1",
            "requested_network": "::1",
            "covers": true,
        })
    );
    assert!(trusted(&service).await.is_empty());

    // An IPv4 entry is found and named the same way.
    let second = support::service().await;
    allow(&second, "127.0.0.0/8", "Loopback").await;
    let (status, body) = trust_tailscale_serve(&second).await;
    assert_eq!(status, 409);
    assert_eq!(body["code"], "spoolman_address_overlap");
    assert_eq!(
        body["overlap"],
        json!({
            "name": "Loopback",
            "network": "127.0.0.0/8",
            "requested_network": "127.0.0.1",
            "covers": true,
        })
    );
    assert!(trusted(&second).await.is_empty());
}
