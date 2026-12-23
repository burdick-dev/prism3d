//! What the Spoolman-compatible API answers besides spools (#123 step 6, ADR 0014): the server,
//! its places and settings, and the filaments and vendors the spools show, which are read only.
//! Each answer is checked against `api/spoolman/spoolman.yaml`.

use crate::support;

use reqwest::Method;
use serde_json::Value;
use serde_json::json;
use support::spoolman::get;
use support::spoolman::listed;
use support::spoolman::red;
use support::spoolman::send;
use support::spoolman::shelf;

#[tokio::test]
async fn the_server_answers_as_the_spoolman_release_it_follows() {
    let service = listed().await;
    let (status, info) = get(&service, "/info").await;
    assert_eq!((status, info["version"].clone()), (200, json!("0.27.1")));
    assert_eq!(
        get(&service, "/health").await,
        (200, json!({ "status": "healthy" }))
    );
    assert_eq!(get(&service, "/field/spool").await, (200, json!([])));
    assert_eq!(get(&service, "/field/printer").await.0, 422);
}

#[tokio::test]
async fn the_root_only_serves_websocket_upgrades() {
    let service = listed().await;
    let (status, body) = get(&service, "/").await;
    assert_eq!(status, 404);
    assert!(body["message"].is_string());
}

#[tokio::test]
async fn the_locations_are_the_places_names() {
    let service = listed().await;
    shelf(&service, "Shelf A").await;
    shelf(&service, "Dry box 2").await;
    let (status, locations) = get(&service, "/location").await;
    assert_eq!(status, 200);
    let names = locations.as_array().expect("names").clone();
    assert!(
        names.contains(&json!("Shelf A")) && names.contains(&json!("Dry box 2")),
        "{locations}"
    );
    let (status, setting) = get(&service, "/setting/locations").await;
    assert_eq!((status, setting["is_set"].clone()), (200, json!(true)));
    let listed: Value =
        serde_json::from_str(setting["value"].as_str().expect("value")).expect("json");
    assert_eq!(listed, locations);
}

#[tokio::test]
async fn a_setting_prism3d_does_not_have_answers_as_not_set() {
    let service = listed().await;
    let (status, currency) = get(&service, "/setting/currency").await;
    assert_eq!(status, 200);
    assert_eq!(
        currency,
        json!({ "value": "\"EUR\"", "is_set": false, "type": "string" })
    );
    assert_eq!(get(&service, "/setting/dashboard_groups").await.0, 404);
}

#[tokio::test]
async fn filaments_and_vendors_are_what_the_spools_show() {
    let service = listed().await;
    red(&service).await;
    red(&service).await;
    let (_, spools) = get(&service, "/spool").await;
    let shown = &spools[0]["filament"];

    let (status, filaments) = get(&service, "/filament").await;
    assert_eq!(status, 200);
    assert_eq!(
        filaments,
        json!([shown]),
        "two spools of one filament show it once"
    );
    let (status, filament) = get(&service, &format!("/filament/{}", shown["id"])).await;
    assert_eq!((status, &filament), (200, shown));

    let (status, vendors) = get(&service, "/vendor").await;
    assert_eq!(status, 200);
    assert_eq!(vendors, json!([shown["vendor"]]));
    let (status, vendor) = get(&service, &format!("/vendor/{}", shown["vendor"]["id"])).await;
    assert_eq!((status, &vendor), (200, &shown["vendor"]));

    assert_eq!(get(&service, "/filament/99").await.0, 404);
    assert_eq!(get(&service, "/vendor/99").await.0, 404);
}

#[tokio::test]
async fn a_filament_or_a_vendor_is_never_changed_here() {
    let service = listed().await;
    red(&service).await;
    let refusals = [
        (Method::POST, "/filament", 400),
        (Method::PATCH, "/filament/1", 400),
        (Method::DELETE, "/filament/1", 403),
        (Method::POST, "/vendor", 400),
        (Method::PATCH, "/vendor/1", 400),
        (Method::DELETE, "/vendor/1", 400),
    ];
    for (method, path, refused) in refusals {
        let (status, body) = send(&service, method.clone(), path, Some(r#"{"name":"Mine"}"#)).await;
        assert_eq!(status, refused, "{method} {path}: {body}");
        assert!(body["message"].is_string());
    }
    let (_, filament) = get(&service, "/filament/1").await;
    assert_ne!(filament["name"], "Mine");
}
