use super::*;
use chrono::{DateTime, TimeDelta, Utc};

async fn dryer(app: &App, name: &str) -> String {
    let place = body(
        browser(MEMBER)
            .post(format!("{}/api/filament/places", app.url))
            .json(&json!({"kind":"dryer","name":name})),
        201,
    )
    .await;
    place["code"].as_str().unwrap().to_owned()
}

async fn roll(app: &App) -> String {
    let stock = body(
        browser(MEMBER)
            .post(format!("{}/api/filament/spools", app.url))
            .json(&json!({
                "color_id": crate::support::BASIC_RED,
                "starting_weight_grams": 1000,
                "bought_as": "spool",
            })),
        201,
    )
    .await;
    stock["spools"][0]["code"].as_str().unwrap().to_owned()
}

async fn session(app: &App, place: &str) -> Value {
    let url = format!("{}/api/filament/automatic-drying/{place}", app.url);
    body(browser(MEMBER).get(url), 200).await["sessions"][0].clone()
}

#[tokio::test]
async fn assisted_start_and_finish_serialize_and_require_a_current_member() {
    let app = app().await;
    let place = dryer(&app, "Dryer").await;
    let other = dryer(&app, "Other").await;
    let code = roll(&app).await;
    let plan = json!({"spools":[code], "target_temperature_celsius":50, "target_hours":4.5});
    let base = format!("{}/api/filament/assisted-drying", app.url);
    let member = browser(MEMBER);
    let start = || member.post(format!("{base}/{place}")).json(&plan).send();
    let (first, second) = tokio::join!(start(), start());
    let mut statuses = [first.unwrap().status(), second.unwrap().status()];
    statuses.sort();
    assert_eq!(statuses, [201, 409]);
    expect(member.post(format!("{base}/{other}")).json(&plan), 409).await;
    let current = session(&app, &place).await;
    let id = current["id"].as_str().unwrap();
    let url = format!("{base}/{place}/{id}/finish");
    let start: DateTime<Utc> = serde_json::from_value(current["started_at"].clone()).unwrap();
    let finish = |at| {
        member
            .post(&url)
            .json(&json!({"revision":current["revision"],"finished_at":at}))
    };
    expect(finish(start), 422).await;
    expect(finish(start + TimeDelta::hours(1)), 422).await;
    let at = start + TimeDelta::milliseconds(1);
    app.active.store(false, Ordering::SeqCst);
    expect(finish(at), 403).await;
    app.active.store(true, Ordering::SeqCst);
    let (first, second) = tokio::join!(finish(at).send(), finish(at).send());
    let mut statuses = [first.unwrap().status(), second.unwrap().status()];
    statuses.sort();
    assert_eq!(statuses, [204, 409]);
    let saved = session(&app, &place).await;
    assert_eq!(saved["ended_at"], json!(at));
    assert_eq!(saved["target_seconds"], 16200);
    assert_eq!(saved["peak_temperature_celsius"], Value::Null);
}

#[tokio::test]
async fn assisted_selection_tracks_departure_and_return_without_moving_stock() -> sqlx::Result<()> {
    let app = app().await;
    let place = dryer(&app, "Dryer").await;
    let code = roll(&app).await;
    let other = roll(&app).await;
    let plan = json!({"spools":[code], "target_temperature_celsius":50, "target_hours":4});
    let base = format!("{}/api/filament/assisted-drying/{place}", app.url);
    let member = browser(MEMBER);
    expect(member.post(&base).json(&plan), 201).await;
    let count: i64 = crate::owner_sql!(
        &app.db.pool,
        sqlx::query_scalar("select count(*) from spools where place_id is not null"),
        fetch_one
    )?;
    assert_eq!(count, 0);
    // Both rolls arrive, but only the chosen spool belongs to the plan.
    for (spool, destination) in [
        (&other, Some(&place)),
        (&code, Some(&place)),
        (&code, None),
        (&code, Some(&place)),
    ] {
        let request = member
            .put(format!("{}/api/filament/spools/{spool}/place", app.url))
            .json(&json!({"place": destination}));
        assert_eq!(body(request, 200).await["code"], *spool);
    }
    let active = session(&app, &place).await;
    let visits = active["spools"].as_array().unwrap();
    assert_eq!(visits.len(), 2);
    assert!(visits[0]["ended_at"].is_string());
    assert_eq!(visits[1]["ended_at"], Value::Null);
    let id = active["id"].as_str().unwrap();
    let finish = member
        .post(format!("{base}/{id}/finish"))
        .json(&json!({"revision":active["revision"]}));
    expect(finish, 204).await;
    let saved = session(&app, &place).await;
    assert_eq!(saved["spools"][0], visits[0]);
    assert_eq!(saved["spools"][1]["ended_at"], saved["ended_at"]);
    let spools: Vec<String> = crate::owner_sql!(
        &app.db.pool,
        sqlx::query_scalar("select code from spools join drying_entry_spools on spool_id = id"),
        fetch_all
    )?;
    assert!(!spools.contains(&other));
    assert_eq!(spools, [code.clone(), code]);
    Ok(())
}
