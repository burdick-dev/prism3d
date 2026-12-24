use super::*;

#[tokio::test]
async fn replacing_the_meter_interrupts_recording_and_preserves_the_original_source() {
    let dryer = Dryer::new(support::service().await).await;
    let spool = dryer.spool(Some(&dryer.code)).await;
    dryer.enable().await;
    let pool = &dryer.service.pool;
    let original: uuid::Uuid = crate::owner_sql!(
        pool,
        sqlx::query_scalar("select revision from place_climate_bindings"),
        fetch_one
    )
    .unwrap();
    dryer.publish(&[Watts(-55, 63.), Watts(-45, 59.)]).await;
    let active = dryer.wait_for("active").await;
    assert_eq!(active["watts"], 59.);
    assert_eq!(active["spools"][0]["code"], spool);
    assert_eq!(active["spools"][0]["ended_at"], Value::Null);
    dryer.bind(json!({"power":"sensor.replacement"})).await;
    let review = dryer.wait_for("review").await;
    assert_eq!(review["id"], active["id"]);
    assert_eq!(review["reason"], "interrupted");
    assert_eq!(review["last_reading"], json!(dryer.at(-45)));
    let preserved: uuid::Uuid = crate::owner_sql!(
        pool,
        sqlx::query_scalar("select meter_revision from dryer_sessions"),
        fetch_one
    )
    .unwrap();
    assert_eq!(preserved, original);
    assert!(dryer.history(&spool).await.is_empty());
}

#[tokio::test]
async fn a_second_service_resumes_an_active_session_without_recording_it_twice() {
    let dryer = Dryer::new(support::service().await).await;
    let spool = dryer.spool(Some(&dryer.code)).await;
    dryer.enable().await;
    dryer.publish(&[Watts(-70, 50.0), Watts(-60, 55.0)]).await;
    let active = dryer.wait_for("active").await;
    assert_eq!(active["started_at"], json!(dryer.at(-70)));
    assert_eq!(active["ended_at"], Value::Null);

    let service = &dryer.service;
    let restarted = support::service_on_shared(service).await;
    let admin = workshop_client("admin");
    let url = format!("http://{restarted}{}", dryer.path);
    let resumed = expect(admin.get(&url), 200).await;
    assert_eq!(resumed["sessions"][0]["id"], active["id"]);
    let mut changed = config();
    changed["start_seconds"] = json!(5);
    expect(admin.put(&url).json(&changed), 409).await;
    expect(admin.delete(&url), 409).await;
    let review = dryer.review_url(&active);
    let edit = dryer.correction(&active, &spool, -70, -50);
    expect(admin.put(&review).json(&edit), 409).await;
    let revision = active["revision"].as_str().unwrap();
    expect(admin.delete(format!("{review}?revision={revision}")), 409).await;

    dryer
        .publish(&[Watts(-60, 55.0), Watts(-40, 1.0), Watts(-20, 1.0)])
        .await;
    let recorded = dryer.wait_for("recorded").await;
    assert_eq!(recorded["id"], active["id"]);
    assert_eq!(recorded["ended_at"], json!(dryer.at(-40)));
    assert_eq!(recorded["energy_kwh"], Value::Null);
    assert_eq!(
        expect(admin.get(&url), 200).await["sessions"],
        json!([recorded])
    );
    let history = dryer.history(&spool).await;
    assert_eq!(history.len(), 1);
    assert_eq!(history[0]["automatic_session_id"], active["id"]);
    assert_duration(&history[0], 30.0);
    assert_eq!(history[0]["session_energy_kwh"], Value::Null);
}

#[tokio::test]
async fn lost_power_is_not_standby_and_reconnecting_mid_run_does_not_start_another_session() {
    let dryer = Dryer::new(support::standalone().await).await;
    let spool = dryer.spool(Some(&dryer.code)).await;
    dryer.enable().await;
    dryer
        .publish(&[
            Watts(-180, 50.0),
            Watts(-170, 55.0),
            Unavailable(-160),
            Unavailable(-130),
            Watts(-120, 50.0),
            Watts(-110, 51.0),
            Watts(-100, 1.0),
            Watts(-80, 1.0),
        ])
        .await;
    let review = dryer.wait_for("review").await;
    assert_eq!(review["reason"], "interrupted");
    assert_eq!(review["started_at"], json!(dryer.at(-180)));
    assert_eq!(review["ended_at"], Value::Null);
    assert_eq!(review["detected_end"], Value::Null);
    assert!(dryer.history(&spool).await.is_empty());

    // Only a fresh run after sustained standby may make new history.
    dryer
        .publish(&[
            Watts(-70, 60.0),
            Watts(-60, 62.0),
            Watts(-50, 1.0),
            Watts(-30, 1.0),
        ])
        .await;
    let next = dryer.wait_for("recorded").await;
    assert_eq!(next["started_at"], json!(dryer.at(-70)));
    assert_ne!(next["id"], review["id"]);
    let sessions = dryer.sessions().await;
    assert_eq!(sessions.len(), 2, "{sessions:?}");
    assert!(sessions.contains(&review));
    let history = dryer.history(&spool).await;
    assert_eq!(history.len(), 1);
    assert_eq!(history[0]["automatic_session_id"], next["id"]);

    let edit = dryer.correction(&review, &spool, -180, -105);
    let id = review["id"].as_str().unwrap();
    let path = format!("{}/{id}", dryer.path);
    let (status, body) = dryer.service.send(Method::PUT, &path, Some(edit)).await;
    assert_eq!(status, 204, "{body}");
    let history = dryer.history(&spool).await;
    assert_eq!(history.len(), 2);
    assert_eq!(history[1]["automatic_session_id"], review["id"]);
    assert_eq!(history[1]["corrected"], true);
    assert_duration(&history[1], 75.0);
}

#[tokio::test]
async fn an_empty_dryer_keeps_its_times_for_review_and_only_a_valid_assignment_adds_history() {
    let dryer = Dryer::new(support::service().await).await;
    let spool = dryer.spool(None).await;
    dryer.enable().await;
    dryer
        .publish(&[
            Watts(-100, 50.0),
            Watts(-90, 55.0),
            Watts(-40, 0.0),
            Watts(-20, 0.0),
        ])
        .await;
    let review = dryer.wait_for("review").await;
    assert_eq!(review["reason"], "unassigned");
    assert_eq!(review["spools"], json!([]));
    assert_eq!(review["started_at"], json!(dryer.at(-100)));
    assert_eq!(review["ended_at"], json!(dryer.at(-40)));
    let place = format!("/api/filament/places/{}", dryer.code);
    assert_eq!(
        dryer.service.send(Method::DELETE, &place, None).await.0,
        409
    );
    let member = workshop_client("member");
    let url = dryer.review_url(&review);
    let edit = dryer.correction(&review, &spool, -100, -40);
    let visit = &edit["spools"][0];
    for (spools, status) in [
        (json!([]), 422),
        (json!([visit, visit]), 422),
        (dryer.visits("00000", -100, -40), 404),
        (dryer.visits(&spool, -101, -40), 422),
        (dryer.visits(&spool, -100, -39), 422),
        (dryer.visits(&spool, -50, -60), 422),
    ] {
        let mut invalid = edit.clone();
        invalid["spools"] = spools;
        expect(member.put(&url).json(&invalid), status).await;
    }
    for end in [json!(dryer.at(-101)), json!("2999-01-01T00:00:00Z")] {
        let mut invalid = edit.clone();
        invalid["ended_at"] = end;
        expect(member.put(&url).json(&invalid), 422).await;
    }
    assert_eq!(
        dryer.sessions().await.as_slice(),
        std::slice::from_ref(&review)
    );
    assert!(dryer.history(&spool).await.is_empty());
    expect(member.put(&url).json(&edit), 204).await;
    let saved = dryer.sessions().await;
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0]["status"], "recorded");
    assert_eq!(saved[0]["reason"], Value::Null);
    assert_eq!(saved[0]["id"], review["id"]);
    assert_eq!(saved[0]["spools"], edit["spools"]);
    let history = dryer.history(&spool).await;
    assert_eq!(history.len(), 1);
    assert_eq!(history[0]["automatic_session_id"], review["id"]);
}
