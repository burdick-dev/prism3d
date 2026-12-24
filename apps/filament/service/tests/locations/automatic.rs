//! Automatic drying through the browser API and the service's background worker (#495).

mod assisted;
mod fixture;
mod recovery;

use std::time::Duration;

use reqwest::{Client, Method, RequestBuilder};
use serde_json::{Value, json};

use crate::support::{self, workshop_client};
use fixture::{Dryer, Sample::*, config};

async fn expect(request: RequestBuilder, status: u16) -> Value {
    let response = request.send().await.unwrap();
    let actual = response.status();
    let body = response.json().await.unwrap_or(Value::Null);
    assert_eq!(actual, status, "{body}");
    body
}

impl Dryer {
    async fn sessions(&self) -> Vec<Value> {
        let (status, body) = self.service.send(Method::GET, &self.path, None).await;
        assert_eq!(status, 200, "{body}");
        body["sessions"].as_array().unwrap().clone()
    }

    async fn wait_for(&self, status: &str) -> Value {
        tokio::time::timeout(Duration::from_secs(10), self.session_with_status(status))
            .await
            .unwrap_or_else(|_| panic!("expected a {status} session"))
    }

    async fn session_with_status(&self, status: &str) -> Value {
        loop {
            if let Some(found) = self
                .sessions()
                .await
                .into_iter()
                .find(|s| s["status"] == status)
            {
                return found;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    fn review_url(&self, session: &Value) -> String {
        let id = session["id"].as_str().unwrap();
        self.service.url(&format!("{}/{id}", self.path))
    }

    fn visits(&self, code: &str, start: i64, end: i64) -> Value {
        json!([{"code":code, "started_at":self.at(start), "ended_at":self.at(end)}])
    }

    fn correction(&self, session: &Value, code: &str, start: i64, end: i64) -> Value {
        json!({
            "revision":session["revision"], "started_at":self.at(start), "ended_at":self.at(end),
            "spools":self.visits(code, start, end)
        })
    }

    async fn wait_for_background_recording(&self) {
        tokio::time::timeout(Duration::from_secs(10), async {
            while !crate::owner_sql!(
                &self.service.pool,
                sqlx::query_scalar::<_, bool>(
                    "select exists (select 1 from drying_entries where duration_seconds is not null)",
                ),
                fetch_one
            )
            .unwrap()
            {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        })
        .await
        .expect("the worker records a completed run before anyone opens the API");
    }

    async fn history(&self, code: &str) -> Vec<Value> {
        let spool = self
            .service
            .get(&format!("/api/filament/spools/{code}"))
            .await;
        spool["drying"]
            .as_array()
            .expect("spool's drying history")
            .clone()
    }
}

fn assert_duration(entry: &Value, seconds: f64) {
    let elapsed = entry["hours"].as_f64().expect("elapsed hours") * 3600.0;
    assert!(
        (elapsed - seconds).abs() < 0.001,
        "{elapsed}s vs {seconds}s"
    );
}

#[tokio::test]
async fn only_a_dryer_with_current_power_and_valid_settings_can_be_configured() {
    let dryer = Dryer::new(support::service().await).await;
    let service = &dryer.service;
    let (status, shelf) = service
        .post(
            "/api/filament/places",
            json!({"name":"Shelf", "kind":"shelf"}),
        )
        .await;
    assert_eq!(status, 201);
    for (code, expected) in [("OOO", 404), (shelf["code"].as_str().unwrap(), 422)] {
        let path = format!("/api/filament/automatic-drying/{code}");
        let (status, body) = service.send(Method::PUT, &path, Some(config())).await;
        assert_eq!(status, expected, "{body}");
    }
    let path = &dryer.path;
    dryer.bind(json!({"energy":"sensor.energy"})).await;
    assert_eq!(service.get(path).await["power_linked"], false);
    assert_eq!(service.send(Method::PUT, path, Some(config())).await.0, 409);
    dryer.enable().await;
    for (field, invalid) in [
        ("standby_watts", json!(-1)),
        ("standby_watts", json!(40)),
        ("start_watts", json!(2)),
        ("start_watts", json!(100001)),
        ("start_seconds", json!(0)),
        ("start_seconds", json!(86401)),
        ("stop_seconds", json!(0)),
        ("stop_seconds", json!(1.5)),
        ("stop_seconds", json!(86401)),
        ("switch", json!("switch.dryer")),
    ] {
        let mut form = config();
        form[field] = invalid;
        let (status, body) = service.send(Method::PUT, path, Some(form)).await;
        assert_eq!(status, 422, "{field}: {body}");
    }
    let saved = service.get(path).await;
    assert_eq!(saved["config"], config());
    assert_eq!(saved["power_linked"], true);
    assert_eq!(saved["sessions"], json!([]));
    assert_eq!(service.send(Method::DELETE, path, None).await.0, 204);
    assert_eq!(service.get(path).await["config"], Value::Null);

    sqlx::query(
        "update home_assistant_connection set source_id=gen_random_uuid(), revision=default",
    )
    .execute(&service.host_pool)
    .await
    .unwrap();
    assert_eq!(service.get(path).await["power_linked"], false);
    assert_eq!(service.send(Method::PUT, path, Some(config())).await.0, 409);
}

#[tokio::test]
async fn bundled_observes_one_elapsed_run_and_allows_member_corrections() {
    let dryer = Dryer::new(support::service().await).await;
    cycle(dryer, workshop_client("guest"), workshop_client("member")).await;
}

#[tokio::test]
async fn standalone_observes_one_elapsed_run_and_allows_member_corrections() {
    let (service, member) = support::local::with_member().await;
    cycle(Dryer::new(service).await, Client::new(), member.client(0)).await;
}

async fn cycle(dryer: Dryer, guest: Client, member: Client) {
    let original = dryer.spool(Some(&dryer.code)).await;
    let replacement = dryer.spool(None).await;
    dryer.enable().await;
    let url = dryer.service.url(&dryer.path);
    for reader in [&guest, &member] {
        expect(reader.put(&url).json(&config()), 403).await;
        expect(reader.delete(&url), 403).await;
    }
    dryer
        .publish(&[
            Watts(-200, 1.0),
            Watts(-160, 200.0), // A spike, not a session or the eventual peak.
            Watts(-151, 200.0),
            Watts(-150, 1.0),
            Kwh(-120, 100.0),
            Watts(-120, 48.0),
            Watts(-110, 55.0),
            Watts(-100, 2.0),
            Watts(-85, 1.0),
            Watts(-81, 68.0), // The thermostat was off for 19 of the 20 seconds.
            Watts(-70, 45.0),
            Kwh(-60, 100.125),
            Watts(-60, 1.0),
            Watts(-41, 1.0),
            Watts(-40, 1.0),
            Watts(-40, 1.0),
            Watts(-20, 1.0),
        ])
        .await;
    dryer.wait_for_background_recording().await;
    let page = expect(guest.get(&url), 200).await;
    assert_eq!(page["meter_name"], Value::Null);
    let sessions = page["sessions"].as_array().unwrap();
    assert_eq!(sessions.len(), 1, "{sessions:?}");
    let run = &sessions[0];
    check_cycle(&dryer, run, &original).await;
    correct(&dryer, &guest, &member, run, &original, &replacement).await;
}

async fn check_cycle(dryer: &Dryer, run: &Value, original: &str) {
    assert_eq!(run["status"], "recorded");
    assert_eq!(run["reason"], Value::Null);
    assert_eq!(run["corrected"], false);
    assert_eq!(run["started_at"], json!(dryer.at(-120)));
    assert_eq!(run["ended_at"], json!(dryer.at(-60)));
    assert_eq!(run["peak_watts"], 68.0);
    assert_eq!(run["energy_kwh"], 0.125);
    assert_eq!(
        run["spools"],
        json!([{"code":original, "started_at":dryer.at(-120), "ended_at":dryer.at(-60)}])
    );
    let history = dryer.history(original).await;
    assert_eq!(history.len(), 1);
    assert_eq!(history[0]["started_at"], run["started_at"]);
    assert_duration(&history[0], 60.0);
    assert_eq!(history[0]["corrected"], false);
    check_provenance(&history[0], run, &dryer.code);
    let id = history[0]["id"].as_str().unwrap();
    let edit = json!({"temperature_celsius":50, "hours":1, "started_at":dryer.at(-120)});
    let (status, body) = dryer
        .service
        .send(
            Method::PATCH,
            &format!("/api/filament/drying/{id}"),
            Some(edit),
        )
        .await;
    assert_eq!(status, 409, "{body}");
}

fn check_provenance(history: &Value, session: &Value, place: &str) {
    assert_eq!(history["automatic_session_id"], session["id"]);
    assert_eq!(history["session_peak_watts"], 68.0);
    assert_eq!(history["session_energy_kwh"], 0.125);
    assert_eq!(history["place"]["code"], place);
    assert_eq!(history["from_ams"], false);
    assert_eq!(history["temperature_celsius"], Value::Null);
}

async fn correct(
    dryer: &Dryer,
    guest: &Client,
    member: &Client,
    run: &Value,
    original: &str,
    replacement: &str,
) {
    let url = dryer.review_url(run);
    let revision = run["revision"].as_str().unwrap();
    let discard = format!("{url}?revision={revision}");
    let correction = dryer.correction(run, replacement, -115, -70);
    expect(guest.put(&url).json(&correction), 403).await;
    expect(guest.delete(&discard), 403).await;
    expect(member.put(&url).json(&correction), 204).await;
    expect(member.put(&url).json(&correction), 409).await;
    expect(member.delete(&discard), 409).await;

    let sessions = dryer.sessions().await;
    assert_eq!(sessions.len(), 1);
    let saved = &sessions[0];
    check_saved(saved, run, &correction);
    assert!(dryer.history(original).await.is_empty());
    let history = dryer.history(replacement).await;
    assert_eq!(history.len(), 1);
    assert_eq!(history[0]["started_at"], correction["started_at"]);
    assert_duration(&history[0], 45.0);
    assert_eq!(history[0]["corrected"], true);
    check_provenance(&history[0], run, &dryer.code);

    let revision = saved["revision"].as_str().unwrap();
    expect(member.delete(format!("{url}?revision={revision}")), 204).await;
    assert!(dryer.sessions().await.is_empty());
    assert!(dryer.history(replacement).await.is_empty());
}

fn check_saved(saved: &Value, run: &Value, correction: &Value) {
    assert_eq!(saved["id"], run["id"]);
    assert_ne!(saved["revision"], run["revision"]);
    assert_eq!(saved["corrected"], true);
    assert_eq!(saved["spools"], correction["spools"]);
    assert_eq!(saved["detected_start"], run["started_at"]);
    assert_eq!(saved["detected_end"], run["ended_at"]);
    assert_eq!(saved["started_at"], correction["started_at"]);
    assert_eq!(saved["ended_at"], correction["ended_at"]);
}
