use super::*;
use crate::sensors;
use std::time::Duration;

async fn wait_for_status(client: &Client, url: &str, expected: &str) {
    tokio::time::timeout(Duration::from_secs(5), async {
        while body(client.get(url), 200).await["state"] != expected {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("App sensor monitor changed status");
}

#[tokio::test]
async fn an_app_rechecks_a_refused_sensor_connection_without_a_manual_editor() {
    let app = app().await;
    let member = browser(MEMBER);
    let url = format!("{}/api/settings/home-assistant/status", app.url);
    wait_for_status(&member, &url, "connected").await;
    for (reject, expected) in [(true, "not_connected"), (false, "connected")] {
        app.sensors.reject_ping.store(reject, Ordering::SeqCst);
        tokio::time::pause();
        tokio::time::advance(Duration::from_secs(11)).await;
        tokio::time::resume();
        wait_for_status(&member, &url, expected).await;
    }
}

#[tokio::test]
async fn sensor_status_and_discovery_never_carry_the_supervisor_token() {
    let app = app().await;
    let admin = browser(ADMIN);
    let settings = format!("{}/api/settings/home-assistant", app.url);
    for client in [&admin, &browser(MEMBER)] {
        let health = body(client.get(format!("{settings}/status")), 200).await;
        assert!(!health.to_string().contains("fixture")); // allow-text-assert: the secret "fixture" is absent
    }
    let discovery = body(admin.get(format!("{settings}/devices")), 200).await;
    assert_eq!(discovery["source"], "supervisor");
    assert!(!discovery.to_string().contains("fixture")); // allow-text-assert: the secret "fixture" is absent
}

#[tokio::test]
async fn supervisor_sensors_are_automatic_but_discovery_and_linking_require_admin() {
    let app = app().await;
    let member = browser(MEMBER);
    let admin = browser(ADMIN);
    let settings = format!("{}/api/settings/home-assistant", app.url);
    let devices = format!("{settings}/devices");
    let status = format!("{settings}/status");
    let snapshot = format!("{}/api/home-assistant/climate/readings", app.url);
    for client in [&admin, &member] {
        expect(client.get(&settings), 404).await;
        expect(client.put(&settings), 404).await;
        expect(client.post(format!("{settings}/test")), 404).await;
        expect(client.get(format!("{settings}/power")), 404).await;
        let health = body(client.get(&status), 200).await;
        assert!(matches!(
            health["state"].as_str(),
            Some("checking" | "connected")
        ));
        assert!(health.get("url").is_none());
    }
    expect(member.get(&devices), 403).await;
    let discovery = body(admin.get(&devices), 200).await;
    assert_eq!(discovery["source"], "supervisor");
    let dryer = body(
        admin
            .post(format!("{}/api/filament/places", app.url))
            .json(&json!({"name":"Dry box", "kind":"dryer"})),
        201,
    )
    .await;
    let place = dryer["code"].as_str().unwrap();
    let url = format!("{}/api/filament/place-climate/{place}", app.url);
    let form = sensors::binding(&discovery);
    expect(member.put(&url).json(&form), 403).await;
    expect(admin.put(&url).json(&form), 200).await;
    let links = body(
        member.get(format!("{}/api/filament/place-climate", app.url)),
        200,
    )
    .await;
    assert_eq!(links["bindings"][0]["source_id"], discovery["source_id"]);
    assert_eq!(links["bindings"][0]["source"], "");
    sensors::check(&body(member.post(&snapshot).json(&sensors::request()), 200).await);
    expect(
        member
            .post(&snapshot)
            .json(&json!({"entities":["sensor.hidden"]})),
        403,
    )
    .await;
    app.sensors.online.store(false, Ordering::SeqCst);
    let outage = expect(member.post(&snapshot).json(&sensors::request()), 503).await;
    assert!(!outage.headers().contains_key("x-filament-access"));
    expect(member.get(format!("{}/api/filament/places", app.url)), 200).await;
    app.sensors.online.store(true, Ordering::SeqCst);
    sensors::check(&body(member.post(&snapshot).json(&sensors::request()), 200).await);
}

#[tokio::test]
async fn withdrawing_admin_access_during_discovery_withholds_the_registry() {
    let app = app().await;
    app.sensors.paused.store(true, Ordering::SeqCst);
    let discovery = browser(ADMIN)
        .get(format!("{}/api/settings/home-assistant/devices", app.url))
        .send();
    tokio::pin!(discovery);
    tokio::select! {
        _ = app.sensors.waiting.notified() => (),
        _ = &mut discovery => panic!("discovery finished before the device snapshot"),
    }
    app.active.store(false, Ordering::SeqCst);
    app.sensors.resume.notify_one();
    let response = discovery.await.unwrap();
    assert_eq!(response.status(), 403);
    assert_eq!(response.headers()["x-filament-access"], "denied");
    assert!(response.bytes().await.unwrap().is_empty());
}
