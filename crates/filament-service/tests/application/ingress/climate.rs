use super::*;
use crate::sensors;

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
        assert!(!health.to_string().contains("fixture"));
        assert!(health.get("url").is_none());
    }
    expect(member.get(&devices), 403).await;
    let discovery = body(admin.get(&devices), 200).await;
    assert_eq!(discovery["source"], "supervisor");
    assert!(!discovery.to_string().contains("fixture"));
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
    sensors::check(&body(member.post(snapshot).json(&sensors::request()), 200).await);
}
