use super::*;
use crate::sensors;
use std::time::Duration;

// The Supervisor fixture sends real state-change notifications. Keep reporting
// the same draw until the subscription, confirmation and worker have caught up.
async fn sustain(app: &App, url: &str, watts: &'static str, status: &str) -> Value {
    let member = browser(MEMBER);
    tokio::time::timeout(Duration::from_secs(15), async {
        let mut events = tokio::time::interval(Duration::from_millis(500));
        loop {
            events.tick().await;
            app.sensors.watts.send_replace(watts);
            let state = body(member.get(url), 200).await;
            if state["sessions"][0]["status"] == status {
                return state["sessions"][0].clone();
            }
        }
    })
    .await
    .unwrap_or_else(|_| panic!("expected a {status} session at {watts} W"))
}

#[tokio::test]
async fn supervisor_power_starts_a_session_only_admins_configure_and_members_can_review() {
    let app = app().await;
    let admin = browser(ADMIN);
    let member = browser(MEMBER);
    let devices = format!("{}/api/settings/home-assistant/devices", app.url);
    let discovery = body(admin.get(devices), 200).await;
    let dryer = body(
        admin
            .post(format!("{}/api/filament/places", app.url))
            .json(&json!({"name":"Test dryer", "kind":"dryer"})),
        201,
    )
    .await;
    let place = dryer["code"].as_str().unwrap();
    let binding = format!("{}/api/filament/place-climate/{place}", app.url);
    expect(admin.put(binding).json(&sensors::binding(&discovery)), 200).await;
    let url = format!("{}/api/filament/automatic-drying/{place}", app.url);
    let config = json!({"start_watts":30,"standby_watts":2,"start_seconds":1,"stop_seconds":1});
    expect(member.put(&url).json(&config), 403).await;
    expect(admin.put(&url).json(&config), 204).await;
    expect(member.delete(&url), 403).await;

    let active = sustain(&app, &url, "54", "active").await;
    assert_eq!(active["peak_watts"], 54.0);
    let review = sustain(&app, &url, "0", "review").await;
    assert_eq!(review["id"], active["id"]);
    assert_eq!(review["reason"], "unassigned");
    let id = review["id"].as_str().unwrap();
    let revision = review["revision"].as_str().unwrap();
    let discard = format!("{url}/{id}?revision={revision}");
    expect(member.delete(discard), 204).await;
    assert_eq!(body(member.get(&url), 200).await["sessions"], json!([]));
    expect(admin.delete(&url), 204).await;
}
