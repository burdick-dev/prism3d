//! Each client's contract in `api/spoolman/clients/`, driven against the service (#123 step 6,
//! ADR 0014): every call it makes, with the body it sends, is answered with a status it expects,
//! as `api/spoolman/spoolman.yaml` describes, and with every field it needs. The spool is then
//! checked in the public API. A contract's websockets are driven by the websocket tests.

use crate::support;

use reqwest::Method;
use serde_json::Value;
use support::contract;
use support::spoolman;
use support::spoolman::get;
use support::spoolman::listed;
use support::spoolman::number;
use support::spoolman::public_spool;
use support::spoolman::red;
use support::spoolman::remaining;
use support::spoolman::shelf;

/// The values `pointer` names in `answer`, where `*` is every item of a list, so an empty list
/// names none; `None` for one that is missing or `null`.
fn values<'a>(answer: &'a Value, pointer: &str) -> Vec<Option<&'a Value>> {
    let mut found = vec![Some(answer)];
    for segment in pointer.split('/').skip(1) {
        found = found
            .into_iter()
            .flat_map(|value| match (segment, value) {
                ("*", Some(Value::Array(items))) => items.iter().map(Some).collect(),
                ("*", _) => vec![None],
                (name, value) => vec![value.and_then(|value| value.get(name))],
            })
            .map(|value| value.filter(|value| !value.is_null()))
            .collect();
    }
    found
}

/// Makes each call `client`'s contract lists, and checks each answer as the client reads it.
async fn drive(client: &str) {
    let service = listed().await;
    shelf(&service, "Shelf A").await;
    shelf(&service, "Dry box 2").await;
    let code = red(&service).await;
    let id = number(&service, &code).await.to_string();
    let contract = contract::read(&format!("api/spoolman/clients/{client}.yaml"));
    for call in contract["calls"].as_array().expect("calls") {
        let Some(path) = call["path"].as_str() else {
            continue;
        };
        let path = path.replace("{spool_id}", &id);
        let method = call["method"].as_str().expect("method").to_uppercase();
        let method = Method::from_bytes(method.as_bytes()).expect("method");
        let (status, answer) = match call.get("body") {
            Some(body) => spoolman::call(&service, method.clone(), &path, body.clone()).await,
            None => spoolman::send(&service, method.clone(), &path, None).await,
        };
        let answers = call["answers"].as_object().expect("answers");
        let succeeds = answers.keys().any(|status| status.starts_with('2'));
        assert!(
            answers.contains_key(&status.to_string()) && (!succeeds || status < 300),
            "{client}: {method} {path} answered {status}: {answer}"
        );
        let needs = answers[&status.to_string()]["needs"].as_array().cloned();
        for pointer in needs.unwrap_or_default() {
            let pointer = pointer.as_str().expect("pointer");
            let found = values(&answer, pointer);
            assert!(
                found.iter().all(Option::is_some),
                "{client}: {method} {path} answered without {pointer}: {answer}"
            );
        }
    }
    let (_, spool) = get(&service, &format!("/spool/{id}")).await;
    assert_eq!(public_spool(&service, &code).await["code"], code);
    let left = spool["remaining_weight"].as_f64().expect("remaining");
    assert!(
        (remaining(&service, &code).await - left).abs() < 0.001,
        "{client}"
    );
}

#[test]
fn a_pointer_names_each_item_of_a_list() {
    let answer = serde_json::json!([{ "id": 1, "filament": { "density": 1.24 } }, { "id": 2 }]);
    let densities = values(&answer, "/*/filament/density");
    assert_eq!(densities.len(), 2);
    assert!(densities[0].is_some() && densities[1].is_none());
    assert!(values(&answer, "/*/id").iter().all(Option::is_some));
    assert!(values(&serde_json::json!([]), "/*/key").is_empty());
    assert_eq!(values(&answer, "/missing"), [None]);
}

#[tokio::test]
async fn moonraker() {
    drive("moonraker").await;
}

#[tokio::test]
async fn octoprint_spoolman() {
    drive("octoprint-spoolman").await;
}

#[tokio::test]
async fn home_assistant() {
    drive("home-assistant").await;
}

#[tokio::test]
async fn mainsail() {
    drive("mainsail").await;
}

#[tokio::test]
async fn fluidd() {
    drive("fluidd").await;
}
