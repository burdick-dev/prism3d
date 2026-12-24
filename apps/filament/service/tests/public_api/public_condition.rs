//! What is observed about a spool through the public API (#123 step 6, ADR 0021): filament a print
//! used, reported by weight or length and counted once per report id, and what the spool weighs.

use crate::support;

use filament_service::Database;
use reqwest::Method;
use serde_json::Value;
use serde_json::json;
use support::BASIC_RED;
use support::Service;
use support::contract;
use support::public;
use support::public::Answer;
use support::public::Call;
use support::service;

const USAGE: &str = "/spools/{code}/usage";
const WEIGHINGS: &str = "/spools/{code}/weighings";

/// A full 1000 g spool of Basic Red, 1.75 mm at 1.26 g/cm³, on its own 250 g spool.
async fn spool(service: &Service, own_spool: Option<u32>) -> String {
    service
        .add(json!({
            "color_id": BASIC_RED,
            "starting_weight_grams": 1000,
            "bought_as": "spool",
            "empty_spool_weight_grams": own_spool,
        }))
        .await
}

async fn post(service: &Service, token: &str, template: &str, code: &str, body: Value) -> Answer {
    let path = template.replace("{code}", code);
    public::call(
        service,
        token,
        Call::new(Method::POST, template, &path).body(body),
    )
    .await
}

fn remaining(spool: &Value) -> Value {
    spool["amount"]["remaining"].clone()
}

#[tokio::test]
async fn a_report_is_counted_once_per_id_and_its_print_is_listed_on_the_spool() {
    check_usage_reports(service().await).await;
}

#[tokio::test]
async fn standalone_counts_each_report_once_and_shows_client_prints_in_the_app() {
    check_usage_reports(support::local::required().await).await;
}

async fn check_usage_reports(service: Service) {
    let code = spool(&service, Some(250)).await;
    let reader = public::client(&service, &["spools:read"]).await;
    let first = public::client(&service, &["condition:write"]).await;
    let second = public::client(&service, &["condition:write"]).await;
    let example = contract::example("UsageRequest");

    let denied = post(&service, &reader.token, USAGE, &code, example.clone()).await;
    assert_eq!(denied.status, 403, "{}", denied.body);
    let used = post(&service, &first.token, USAGE, &code, example.clone()).await;
    assert_eq!(used.status, 200, "{}", used.body);
    assert_eq!(
        remaining(&used.body),
        json!({ "value": 989.635, "unit": "g" }),
        "3.42 m of 1.75 mm at 1.26 g/cm³"
    );
    let again = post(&service, &first.token, USAGE, &code, example.clone()).await;
    assert_eq!(again.status, 200, "{}", again.body);
    assert_eq!(
        remaining(&again.body),
        remaining(&used.body),
        "a retry is not counted"
    );
    let mut reused = example.clone();
    reused["amount"] = json!({ "value": 5, "unit": "g" });
    let refused = post(&service, &first.token, USAGE, &code, reused).await;
    assert_eq!(refused.status, 409, "{}", refused.body);
    let theirs = post(&service, &second.token, USAGE, &code, example).await;
    assert_eq!(
        remaining(&theirs.body),
        json!({ "value": 979.27, "unit": "g" }),
        "another client's id is its own"
    );

    let mut more = json!({ "amount": { "value": 2, "unit": "g" }, "print": { "id": "octoprint-7c1e", "outcome": "failed" } });
    post(&service, &first.token, USAGE, &code, more.clone()).await;
    more["print"]["id"] = json!("plain");
    more["print"]["outcome"] = json!("cancelled");
    post(&service, &first.token, USAGE, &code, more).await;
    let page = service.get(&format!("/api/filament/spools/{code}")).await;
    assert_reported_prints(&page);
}

fn assert_reported_prints(page: &Value) {
    let prints: Vec<(Value, Value, Value)> = page["prints"]
        .as_array()
        .expect("prints")
        .iter()
        .map(|print| {
            (
                print["name"].clone(),
                print["state"].clone(),
                print["grams"].clone(),
            )
        })
        .collect();
    assert_eq!(
        prints.len(),
        3,
        "one print for each client and print id: {prints:?}"
    );
    assert!(prints.contains(&(json!("Benchy"), json!("failed"), json!(12.365))));
    assert!(prints.contains(&(json!("Benchy"), json!("finished"), json!(10.365))));
    assert!(prints.contains(&(Value::Null, json!("stopped"), json!(2.0))));
}

#[tokio::test]
async fn a_report_takes_no_more_than_is_left_and_is_refused_what_it_cannot_weigh() {
    let service = service().await;
    let client = public::client(&service, &["condition:write"]).await;
    let token = client.token.as_str();
    let code = spool(&service, Some(250)).await;
    let all = json!({ "amount": { "value": 1.5, "unit": "kg" } });
    let emptied = post(&service, token, USAGE, &code, all.clone()).await;
    assert_eq!(
        remaining(&emptied.body),
        json!({ "value": 0.0, "unit": "g" })
    );
    assert_eq!(
        emptied.body["state"], "in_stock",
        "a report never uses a spool up"
    );

    let wrong = json!({ "amount": { "value": -3, "unit": "g" }, "report_id": "" });
    let path = USAGE.replace("{code}", &code);
    let invalid = public::call(
        &service,
        token,
        Call::new(Method::POST, USAGE, &path).wrong_body(wrong),
    )
    .await;
    assert_eq!(invalid.status, 422, "{}", invalid.body);
    let missing = post(&service, token, USAGE, "ZZZZZ", all).await;
    assert_eq!(missing.status, 404);

    let tiny = json!({ "amount": { "value": 0.0001, "unit": "g" } });
    let nothing = post(&service, token, USAGE, &code, tiny).await;
    assert_eq!(
        nothing.status, 422,
        "less than a thousandth of a gram: {}",
        nothing.body
    );

    let used_up = spool(&service, Some(250)).await;
    service
        .send(
            Method::POST,
            &format!("/api/filament/spools/{used_up}/used-up"),
            None,
        )
        .await;
    let finished = post(
        &service,
        token,
        USAGE,
        &used_up,
        json!({ "amount": { "value": 3, "unit": "g" } }),
    )
    .await;
    assert_eq!(finished.status, 409, "{}", finished.body);
}

#[tokio::test]
async fn a_weighing_with_the_spool_takes_its_empty_weight_off() {
    let service = service().await;
    let client = public::client(&service, &["condition:write"]).await;
    let token = client.token.as_str();
    let code = spool(&service, Some(250)).await;

    let weighed = post(
        &service,
        token,
        WEIGHINGS,
        &code,
        contract::example("WeighingRequest"),
    )
    .await;
    assert_eq!(weighed.status, 200, "{}", weighed.body);
    assert_eq!(
        remaining(&weighed.body),
        json!({ "value": 763.4, "unit": "g" })
    );
    let net = json!({ "weight": { "value": 1, "unit": "lb" }, "includes_spool": false });
    let set = post(&service, token, WEIGHINGS, &code, net).await;
    assert_eq!(
        remaining(&set.body),
        json!({ "value": 453.592, "unit": "g" })
    );
    let empty = json!({ "weight": { "value": 0, "unit": "g" }, "includes_spool": false });
    let used_up = post(&service, token, WEIGHINGS, &code, empty).await;
    assert_eq!(used_up.body["state"], "used_up", "0 g left uses it up");

    let unknown = spool(&service, None).await;
    let refused = post(
        &service,
        token,
        WEIGHINGS,
        &unknown,
        contract::example("WeighingRequest"),
    )
    .await;
    assert_eq!(
        refused.status, 409,
        "no empty weight to take off: {}",
        refused.body
    );
    let reader = public::client(&service, &["spools:read"]).await;
    let denied = post(
        &service,
        &reader.token,
        WEIGHINGS,
        &unknown,
        contract::example("WeighingRequest"),
    )
    .await;
    assert_eq!(denied.status, 403);
}

#[tokio::test]
async fn a_clients_prints_move_with_a_deleted_spool_and_join_its_print_on_the_replacement() {
    check_replacement(service().await).await;
}

#[tokio::test]
async fn standalone_moves_client_prints_and_retry_protection_to_the_replacement() {
    check_replacement(support::local::required().await).await;
}

async fn check_replacement(service: Service) {
    let client = public::client(&service, &["condition:write"]).await;
    let token = client.token.as_str();
    let mistake = spool(&service, Some(250)).await;
    let replacement = spool(&service, Some(250)).await;
    let report = |code: &str| {
        json!({
            "amount": { "value": 30, "unit": "g" },
            "report_id": format!("r-{code}"),
            "print": { "id": "job-1", "name": "Vase" },
        })
    };
    for code in [&mistake, &replacement] {
        let used = post(&service, token, USAGE, code, report(code)).await;
        assert_eq!(used.status, 200, "{}", used.body);
    }
    let plain = json!({ "amount": { "value": 10, "unit": "g" }, "print": { "id": "job-2" } });
    post(&service, token, USAGE, &mistake, plain).await;

    let path = format!("/api/filament/spools/{mistake}");
    let moving = service.get(&format!("{path}/deleting")).await;
    assert_eq!(moving["prints"], 2);
    assert_eq!(moving["grams"], 40.0);
    let (status, body) = service.send(Method::DELETE, &path, None).await;
    assert_eq!(status, 409, "{body}");
    let (status, body) = service
        .send(
            Method::DELETE,
            &format!("{path}?replacement={replacement}"),
            None,
        )
        .await;
    assert_eq!(status, 204, "{body}");
    assert_eq!(service.send(Method::GET, &path, None).await.0, 404);

    let retry = post(&service, token, USAGE, &replacement, report(&mistake)).await;
    assert_eq!(retry.status, 200, "{}", retry.body);
    let kept = service
        .get(&format!("/api/filament/spools/{replacement}"))
        .await;
    assert_merged_prints(&kept);
}

fn assert_merged_prints(kept: &Value) {
    assert_eq!(
        kept["remaining_grams"], 930.0,
        "its 30 g and the moved 40 g"
    );
    let mut prints: Vec<(Value, Value)> = kept["prints"]
        .as_array()
        .expect("prints")
        .iter()
        .map(|print| (print["name"].clone(), print["grams"].clone()))
        .collect();
    prints.sort_by_key(|(name, _)| name.to_string());
    assert_eq!(
        prints,
        [(json!("Vase"), json!(60.0)), (Value::Null, json!(10.0))],
        "one Vase print, with both spools' grams"
    );
}

#[tokio::test]
async fn a_length_is_refused_for_a_spool_whose_density_is_not_known() {
    let service = service().await;
    let client = public::client(&service, &["condition:write"]).await;
    let token = client.token.as_str();
    let code = spool(&service, Some(250)).await;
    let statement = match &service.pool {
        Database::Postgres(_) => {
            "update spools set details = jsonb_set(details, '{filament,density}', 'null') \
             where code = $1"
        }
        Database::Sqlite(_) => {
            "update spools set details = json_set(details, '$.filament.density', null) \
             where code = $1"
        }
    };
    crate::owner_sql!(&service.pool, sqlx::query(statement).bind(&code), execute)
        .expect("no density");
    let length = json!({ "amount": { "value": 2, "unit": "m" } });
    let refused = post(&service, token, USAGE, &code, length).await;
    assert_eq!(refused.status, 409, "{}", refused.body);
    let grams = json!({ "amount": { "value": 6, "unit": "g" } });
    let used = post(&service, token, USAGE, &code, grams).await;
    assert_eq!(
        remaining(&used.body),
        json!({ "value": 994.0, "unit": "g" })
    );
}
