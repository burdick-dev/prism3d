//! Who may reach the Spoolman-compatible API (#123 step 6, ADR 0014): only an address on the
//! allowlist settings keeps, as the proxy reports it, and never a browser. The list starts empty,
//! entries never overlap, and each says when it last made a request.

use crate::support;

use reqwest::Method;
use serde_json::Value;
use serde_json::json;
use support::Service;
use support::service;
use support::spoolman::PRINTER;
use support::spoolman::call;
use support::spoolman::get;
use support::spoolman::public_spool;
use support::spoolman::red;
use support::spoolman::shelf;

const ADDRESSES: &str = "/api/filament/spoolman/addresses";
/// A route Spoolman itself lacks, so an admitted caller is always told it is not served.
const UNSERVED: &str = "/spoolman/api/v2/spool";

async fn settings(
    service: &Service,
    method: Method,
    path: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let mut request = support::workshop_client("admin").request(method, service.url(path));
    if let Some(body) = body {
        request = request.json(&body);
    }
    let response = request.send().await.expect("request");
    let status = response.status().as_u16();
    (status, response.json().await.unwrap_or(Value::Null))
}

async fn add(service: &Service, network: &str, name: &str) -> (u16, Value) {
    let body = json!({ "network": network, "name": name });
    settings(service, Method::POST, ADDRESSES, Some(body)).await
}

async fn listed(service: &Service) -> Vec<Value> {
    let (status, body) = settings(service, Method::GET, ADDRESSES, None).await;
    assert_eq!(status, 200, "{body}");
    body["addresses"].as_array().expect("addresses").clone()
}

/// A request to `/spoolman` as the proxy forwards it from `from`, with any `extra` headers.
async fn spoolman(service: &Service, from: Option<&str>, extra: &[(&str, &str)]) -> (u16, Value) {
    let mut request = reqwest::Client::new().get(service.url(UNSERVED));
    if let Some(from) = from {
        request = request.header("x-prism3d-client-address", from);
    }
    for (name, value) in extra {
        request = request.header(*name, *value);
    }
    let response = request.send().await.expect("request");
    let status = response.status().as_u16();
    (status, response.json().await.expect("a Spoolman message"))
}

/// Whether `from` gets past the allowlist: an admitted caller is told the route is not served yet.
async fn admitted(service: &Service, from: &str) -> bool {
    let (status, body) = spoolman(service, Some(from), &[]).await;
    assert!(body["message"].is_string(), "{body}");
    match status {
        404 => true,
        403 => false,
        other => panic!("{from} was answered {other}: {body}"),
    }
}

#[tokio::test]
async fn nothing_reaches_spoolman_until_an_address_is_added() {
    let service = service().await;
    assert!(listed(&service).await.is_empty());
    let (status, body) = spoolman(&service, Some("192.168.1.42"), &[]).await;
    assert_eq!(status, 403);
    assert_eq!(
        body,
        json!({ "message": "This address may not use the Spoolman-compatible API." })
    );

    let (status, added) = add(&service, " 192.168.1.42 ", " Voron 2.4 · Moonraker ").await;
    assert_eq!(status, 201, "{added}");
    assert_eq!(added["network"], "192.168.1.42");
    assert_eq!(added["name"], "Voron 2.4 · Moonraker");
    assert_eq!(added["last_request_at"], Value::Null);

    assert!(admitted(&service, "192.168.1.42").await);
    assert!(!admitted(&service, "192.168.1.43").await);
    let entries = listed(&service).await;
    assert_eq!(entries.len(), 1);
    assert!(entries[0]["last_request_at"].is_string(), "{entries:?}");
}

#[tokio::test]
async fn standalone_allows_a_listed_client_to_read_locations_move_and_use_a_spool() {
    let service = support::standalone().await;
    let shelf = shelf(&service, "Shelf A").await;
    let code = red(&service).await;
    assert_eq!(get(&service, "/spool").await.0, 403);
    let (status, entry) = add(&service, PRINTER, "Voron").await;
    assert_eq!(status, 201, "{entry}");

    assert_eq!(get(&service, "/location").await, (200, json!(["Shelf A"])));
    let (status, spools) = get(&service, "/spool").await;
    assert_eq!(status, 200, "{spools}");
    let id = spools[0]["id"].as_i64().expect("spool id");
    let path = format!("/spool/{id}");
    let (status, moved) = call(
        &service,
        Method::PATCH,
        &path,
        json!({ "location": "Shelf A" }),
    )
    .await;
    assert_eq!(status, 200, "{moved}");
    assert_eq!(moved["location"], "Shelf A");
    let (status, used) = call(
        &service,
        Method::PUT,
        &format!("{path}/use"),
        json!({ "use_weight": 25 }),
    )
    .await;
    assert_eq!(status, 200, "{used}");
    assert_eq!(used["remaining_weight"], 975.0);
    let (status, read) = get(&service, &path).await;
    assert_eq!(status, 200, "{read}");
    assert_eq!(read["location"], "Shelf A");
    assert_eq!(read["remaining_weight"], 975.0);
    let public = public_spool(&service, &code).await;
    assert_eq!(public["place"]["code"], shelf);
    assert_eq!(public["amount"]["remaining"]["value"], 975.0);
}

#[tokio::test]
async fn only_the_address_the_proxy_reports_counts_and_a_browser_never_gets_in() {
    let service = service().await;
    add(&service, "192.168.1.42", "Voron 2.4").await;
    let (status, _) = spoolman(&service, None, &[("x-forwarded-for", "192.168.1.42")]).await;
    assert_eq!(
        status, 403,
        "a forwarding header the proxy did not set is not trusted"
    );
    let (status, _) = spoolman(&service, Some("printer.local"), &[]).await;
    assert_eq!(status, 403);
    let origin = [("origin", "https://prism3d.example")];
    let (status, _) = spoolman(&service, Some("192.168.1.42"), &origin).await;
    assert_eq!(status, 403, "a browser is refused whatever its address");
    let entries = listed(&service).await;
    assert_eq!(
        entries[0]["last_request_at"],
        Value::Null,
        "no refused request counts"
    );
}

#[tokio::test]
async fn a_range_admits_every_address_in_it_including_one_written_as_ipv6() {
    let service = service().await;
    let (status, added) = add(&service, "192.168.2.42/24", "Printer shelf").await;
    assert_eq!(status, 201, "{added}");
    assert_eq!(added["network"], "192.168.2.0/24", "host bits are cleared");
    assert!(admitted(&service, "192.168.2.7").await);
    assert!(admitted(&service, "::ffff:192.168.2.200").await);
    assert!(!admitted(&service, "192.168.3.7").await);

    let (status, added) = add(&service, "fd00::42", "Home Assistant").await;
    assert_eq!(status, 201, "{added}");
    assert_eq!(added["network"], "fd00::42");
    assert!(admitted(&service, "fd00::42").await);
}

#[tokio::test]
async fn entries_never_overlap_and_a_refusal_names_the_entry_in_the_way() {
    let service = service().await;
    add(&service, "192.168.1.10", "Home Assistant").await;
    let (status, body) = add(&service, "192.168.1.42/16", "Voron 2.4").await;
    assert_eq!(status, 409, "{body}");
    assert_eq!(
        body["error"],
        "192.168.0.0/16 is already covered: Home Assistant's entry, 192.168.1.10, is inside it. \
         Remove that entry first, or add a narrower range."
    );
    add(&service, "10.0.0.0/8", "Lab").await;
    let (status, body) = add(&service, "10.1.2.3", "Bench").await;
    assert_eq!(status, 409, "{body}");
    assert_eq!(
        body["error"],
        "10.1.2.3 is already covered by Lab's entry, 10.0.0.0/8."
    );
    assert_eq!(listed(&service).await.len(), 2);
}

#[tokio::test]
async fn an_entry_needs_an_address_and_a_name() {
    let service = service().await;
    let (status, body) = add(&service, "printer.local", "Voron").await;
    assert_eq!(status, 422);
    assert_eq!(
        body["error"],
        "printer.local is not an address. Write one such as 192.168.1.42, or a range such as \
         192.168.1.40/29."
    );
    let (status, body) = add(&service, "192.168.1.42", "  ").await;
    assert_eq!(
        (status, body["error"].as_str()),
        (422, Some("Say what is at this address."))
    );
    let (status, _) = add(&service, "192.168.1.42", &"x".repeat(81)).await;
    assert_eq!(status, 422);
    let (status, _) = settings(
        &service,
        Method::POST,
        ADDRESSES,
        Some(json!({ "network": 1 })),
    )
    .await;
    assert_eq!(status, 422);
    assert!(listed(&service).await.is_empty());
}

#[tokio::test]
async fn a_removed_address_is_refused_from_its_next_request() {
    let service = service().await;
    let (_, added) = add(&service, "192.168.1.42", "Voron 2.4").await;
    assert!(admitted(&service, "192.168.1.42").await);
    let path = format!("{ADDRESSES}/{}", added["id"].as_str().expect("id"));
    let (status, _) = settings(&service, Method::DELETE, &path, None).await;
    assert_eq!(status, 204);
    assert!(!admitted(&service, "192.168.1.42").await);
    let (status, body) = settings(&service, Method::DELETE, &path, None).await;
    assert_eq!(status, 404, "{body}");
    assert!(listed(&service).await.is_empty());
}
