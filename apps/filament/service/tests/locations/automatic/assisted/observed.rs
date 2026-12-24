use super::*;

impl Dryer {
    // Unlike a new automatic run, a plan is already "active" before the worker runs.
    // Wait for the transaction that processes the observations, not just that status.
    async fn replay(&self, samples: &[fixture::Sample]) {
        self.publish(samples).await;
        tokio::time::timeout(Duration::from_secs(10), async {
            while crate::owner_sql!(
                &self.service.pool,
                sqlx::query_scalar::<_, bool>("select exists (select 1 from dryer_samples)"),
                fetch_one
            )
            .unwrap()
            {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        })
        .await
        .expect("the worker consumed the trace");
    }
}

#[tokio::test]
async fn only_the_current_detection_can_be_claimed_and_manual_finish_requires_standby_to_rearm() {
    let dryer = Dryer::new(support::service().await).await;
    let member = workshop_client("member");
    let spool = dryer.spool(Some(&dryer.code)).await;
    dryer.enable().await;
    dryer.publish(&[Watts(-75, 63.), Watts(-65, 58.)]).await;
    let detected = dryer.wait_for("active").await;
    for field in [
        "target_temperature_celsius",
        "target_seconds",
        "peak_temperature_celsius",
    ] {
        assert_eq!(detected.get(field), Some(&Value::Null), "{field}");
    }
    let mut form = plan(&[&spool]);
    let url = dryer.start_url();
    expect(member.post(&url).json(&form), 409).await;
    form["detected_id"] = json!(Uuid::new_v4());
    expect(member.post(&url).json(&form), 409).await;
    form["detected_id"] = detected["id"].clone();
    let guest = workshop_client("guest");
    expect(guest.post(&url).json(&form), 403).await;
    let id = dryer.start_plan(&member, &form).await;
    assert_eq!(json!(id), detected["id"]);
    expect(member.post(&url).json(&form), 409).await;
    let active = dryer.only_session(id, "active").await;
    assert_eq!(active["started_at"], detected["started_at"]);
    assert_eq!(active["detected_start"], json!(dryer.at(-75)));
    assert_eq!(active["peak_watts"], 63.);
    assert_plan(&active, None);
    let finish = format!("{}/{id}/finish", dryer.start_url());
    expect(guest.post(finish).json(&finish_body(&active)), 403).await;
    let saved = dryer.finish_plan(&member, &active).await;

    // Neither more high readings nor a brief thermostat dip is another session.
    dryer
        .replay(&[
            Watts(-64, 60.),
            Watts(-54, 60.),
            Watts(-53, 1.),
            Watts(-50, 60.),
            Watts(-40, 60.),
        ])
        .await;
    assert_eq!(dryer.only_session(id, "recorded").await, saved);
    dryer
        .publish(&[
            Watts(-39, 1.),
            Watts(-19, 1.),
            Watts(-17, 55.),
            Watts(-7, 55.),
        ])
        .await;
    let next = dryer.wait_for("active").await;
    assert_ne!(next["id"], saved["id"]);
    assert_eq!(next["started_at"], json!(dryer.at(-17)));
    assert_eq!(next["target_seconds"], Value::Null);
    assert_eq!(dryer.sessions().await.len(), 2);
    dryer.assert_history(&spool, &saved).await;
}

#[tokio::test]
async fn standalone_interruption_leaves_a_manual_timer_even_after_power_returns_and_goes_idle() {
    let (service, person) = support::local::with_member().await;
    let dryer = Dryer::new(service).await;
    let member = person.client(0);
    let spool = dryer.spool(None).await;
    dryer.enable().await;
    let id = dryer.start_plan(&member, &plan(&[&spool])).await;
    dryer.backdate(id, -100, 1).await;
    dryer
        .replay(&[
            Watts(-80, 52.),
            Watts(-70, 60.),
            Unavailable(-60),
            Watts(-50, 59.),
            Watts(-40, 59.),
            Watts(-35, 1.),
            Watts(-15, 1.),
        ])
        .await;

    let interrupted = dryer.only_session(id, "active").await;
    assert_eq!(interrupted["power_interrupted"], true);
    assert_eq!(interrupted["started_at"], json!(dryer.at(-100)));
    assert_eq!(interrupted["detected_start"], json!(dryer.at(-80)));
    assert_eq!(interrupted["last_reading"], json!(dryer.at(-70)));
    assert_eq!(interrupted["ended_at"], Value::Null);
    assert_eq!(interrupted["detected_end"], Value::Null);
    assert_eq!(interrupted["spools"][0]["code"], spool);
    assert_eq!(interrupted["spools"][0]["ended_at"], Value::Null);
    assert_plan(&interrupted, None);
    assert!(dryer.history(&spool).await.is_empty());
    let saved = dryer.finish_plan(&member, &interrupted).await;
    dryer.assert_history(&spool, &saved).await;
}

#[tokio::test]
async fn later_detection_and_standby_complete_the_plan_and_correction_keeps_its_measurements() {
    let dryer = Dryer::new(support::service().await).await;
    let member = workshop_client("member");
    let spool = dryer.spool(None).await;
    dryer.enable().await;
    dryer
        .bind(json!({"power":"sensor.watts", "temperature":"sensor.temperature"}))
        .await;
    let id = dryer.start_plan(&member, &plan(&[&spool])).await;
    dryer.backdate(id, -120, 1).await;
    // The plan already owns this dryer even though the meter is not drawing power yet.
    let settings = dryer.service.url(&dryer.path);
    let admin = workshop_client("admin");
    expect(admin.put(&settings).json(&config()), 409).await;
    expect(admin.delete(settings), 409).await;

    dryer
        .replay(&[
            Temperature(-130, 95., "°C"),
            Watts(-130, 1.), // Before the timer.
            Watts(-90, 55.),
            Watts(-80, 70.),
            Temperature(-65, 45., "°C"),
            Watts(-65, 52.),
        ])
        .await;
    let active = dryer.only_session(id, "active").await;
    assert_eq!(active["started_at"], json!(dryer.at(-120)));
    assert_eq!(active["detected_start"], json!(dryer.at(-90)));
    assert_eq!(active["peak_watts"], 70.);
    assert_plan(&active, Some(45.));
    assert!(dryer.history(&spool).await.is_empty());

    dryer
        .publish(&[
            Temperature(-60, 122., "°F"),
            Watts(-60, 58.), // 50 °C
            Temperature(-50, 47., "°C"),
            Watts(-50, 53.),
            Watts(-40, 1.),
            Temperature(-30, 85., "°C"),
            Watts(-30, 1.), // After the actual end.
            Watts(-20, 1.),
        ])
        .await;
    dryer.wait_for_background_recording().await;
    let saved = dryer.only_session(id, "recorded").await;
    assert_eq!(saved["power_interrupted"], false);
    assert_eq!(saved["detected_start"], active["detected_start"]);
    assert_eq!(saved["started_at"], active["started_at"]);
    assert_eq!(saved["detected_end"], json!(dryer.at(-40)));
    assert_eq!(saved["ended_at"], saved["detected_end"]);
    assert_plan(&saved, Some(50.));
    dryer.assert_history(&spool, &saved).await;

    let edit = dryer.correction(&saved, &spool, -110, -45);
    expect(member.put(dryer.review_url(&saved)).json(&edit), 204).await;
    let corrected = dryer.only_session(id, "recorded").await;
    assert_eq!(corrected["corrected"], true);
    assert_eq!(corrected["spools"], edit["spools"]);
    assert_eq!(corrected["started_at"], edit["started_at"]);
    assert_eq!(corrected["ended_at"], edit["ended_at"]);
    assert_eq!(corrected["detected_start"], saved["detected_start"]);
    assert_eq!(corrected["detected_end"], saved["detected_end"]);
    assert_eq!(corrected["peak_watts"], saved["peak_watts"]);
    assert_plan(&corrected, Some(50.));
    dryer.assert_history(&spool, &corrected).await;
}
