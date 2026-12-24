//! Drive actual observations independently from the Admin who sets policy.
use super::*;

async fn policy(app: &App) -> Value {
    let reply = common::client()
        .get(format!("{}/api/printers/recording-policy", app.url))
        .send()
        .await
        .unwrap();
    assert_eq!(reply.status(), 200);
    assert_eq!(reply.headers()["cache-control"], "private, no-store");
    reply.json().await.unwrap()
}

async fn change(app: &App, threshold: &str) -> Value {
    let mut current = policy(app).await;
    current["threshold"] = json!(threshold);
    let saved = common::client()
        .put(format!("{}/api/printers/recording-policy", app.url))
        .json(&current)
        .send()
        .await
        .unwrap();
    assert_eq!(saved.status(), 200);
    let result: Value = saved.json().await.unwrap();
    assert_eq!(result["threshold"], threshold);
    assert_ne!(result["revision"], current["revision"]);
    assert_eq!(policy(app).await, result);
    result
}

#[tokio::test]
async fn only_admins_can_read_or_update_the_workshop_policy_and_stale_edits_conflict() {
    let (db, app) = common::serve_with_database().await;
    let url = format!("{}/api/printers/recording-policy", app.url);
    let initial = policy(&app).await;
    assert_eq!(initial["threshold"], "first_flow");
    let visitor = anonymous::serve(&db).await;
    let guest = format!("{}/api/printers/recording-policy", visitor.url);
    for request in [
        common::client().get(&guest),
        common::client().put(&guest).json(&initial),
    ] {
        assert_eq!(request.send().await.unwrap().status(), 401);
    }
    let member = common::session_cookie(&db.host_pool, common::test_provider().id).await;
    for request in [
        common::client().get(&url),
        common::client().put(&url).json(&initial),
    ] {
        assert_eq!(
            request
                .header("Cookie", &member)
                .send()
                .await
                .unwrap()
                .status(),
            403
        );
    }
    let saved = change(&app, "completion").await;
    let put = |body: Value| common::client().put(&url).json(&body).send();
    assert_eq!(put(initial).await.unwrap().status(), 409);
    for malformed in [
        json!({"threshold":"acceptance"}),
        json!({"threshold":"progress","revision":saved["revision"]}),
        json!({"threshold":"first_flow","revision":saved["revision"],"profile":Uuid::new_v4()}),
    ] {
        assert_eq!(put(malformed).await.unwrap().status(), 422);
    }
    assert_eq!(policy(&app).await, saved);
}

fn report(state: &'static str, id: &'static str, used: Value) -> Print {
    Print {
        state: Some(state),
        file: "same.gcode",
        job_id: Some(id),
        filament_used: used,
        ..Print::default()
    }
}

async fn recorded(db: &Database) -> Vec<(String, String, String)> {
    sqlx::query_as(
        "select printer_job_id, recording_threshold::text, recorded_at::text
         from recorded_prints order by started_at",
    )
    .fetch_all(&db.pool)
    .await
    .unwrap()
}

async fn wait_for_record(db: &Database, native: &str, threshold: &str) -> String {
    for _ in 0..200 {
        let rows = recorded(db).await;
        if let Some((_, policy, time)) = rows.iter().find(|row| row.0 == native) {
            assert_eq!(policy, threshold);
            return time.clone();
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("no recorded print for {native}");
}

#[tokio::test]
async fn heating_progress_and_estimates_are_not_flow_and_cancellation_is_still_an_attempt() {
    let db = common::database().await;
    let Bench { printer, id, .. } = bench(&db, report("printing", "1", json!(0))).await;
    until_jobs(&db, id, &[("same.gcode", Some("1"), false, &["started"])]).await;
    *printer.lock().unwrap() = report("paused", "1", json!("12"));
    until_jobs(
        &db,
        id,
        &[("same.gcode", Some("1"), false, &["started", "paused"])],
    )
    .await;
    *printer.lock().unwrap() = report("cancelled", "1", json!(-1));
    until_jobs(
        &db,
        id,
        &[(
            "same.gcode",
            Some("1"),
            true,
            &["started", "paused", "stopped"],
        )],
    )
    .await;
    assert!(recorded(&db).await.is_empty());
}

#[tokio::test]
async fn flow_survives_restart_and_policy_changes_without_legacy_production_tables() {
    let db = common::database().await;
    let legacy_tables: Vec<String> = sqlx::query_scalar(
        "select table_name from information_schema.tables
         where table_schema = 'public'
           and table_name in ('production_start_authorizations', 'production_bed_reviews',
                              'production_jobs', 'production_requests', 'production_submissions')",
    )
    .fetch_all(&db.pool)
    .await
    .unwrap();
    assert_eq!(legacy_tables, Vec::<String>::new());
    let legacy_column: bool = sqlx::query_scalar(
        "select exists(select from information_schema.columns
         where table_schema = 'public' and table_name in ('jobs', 'recorded_prints')
           and column_name = 'dispatch_review_id')",
    )
    .fetch_one(&db.pool)
    .await
    .unwrap();
    assert!(!legacy_column);
    let Bench { printer, id, app } = bench(&db, report("printing", "1", Value::Null)).await;
    until_jobs(&db, id, &[("same.gcode", Some("1"), false, &["started"])]).await;
    change(&app, "completion").await;
    app.state.printer.sessions().stop(id);
    *printer.lock().unwrap() = report("paused", "1", json!(0.1));
    let restarted = Sessions::new(Duration::from_millis(50));
    prism3d::resume(&db.pool, &reqwest::Client::new(), &restarted)
        .await
        .unwrap();
    let time = wait_for_record(&db, "1", "first_flow").await;
    *printer.lock().unwrap() = report("printing", "1", json!(11.0));
    until_jobs(
        &db,
        id,
        &[(
            "same.gcode",
            Some("1"),
            false,
            &["started", "paused", "resumed"],
        )],
    )
    .await;
    *printer.lock().unwrap() = report("error", "1", json!(0));
    until_jobs(
        &db,
        id,
        &[(
            "same.gcode",
            Some("1"),
            true,
            &["started", "paused", "resumed", "error", "failed"],
        )],
    )
    .await;
    restarted.stop(id);
    assert_eq!(
        recorded(&db).await,
        vec![("1".into(), "first_flow".into(), time)]
    );
}

#[tokio::test]
async fn acceptance_records_a_paused_job_but_completion_requires_a_successful_end() {
    let db = common::database().await;
    let Bench { printer, id, app } = bench(
        &db,
        Print {
            state: Some("standby"),
            ..Print::default()
        },
    )
    .await;
    change(&app, "acceptance").await;
    *printer.lock().unwrap() = report("paused", "1", Value::Null);
    let first = wait_for_record(&db, "1", "acceptance").await;
    change(&app, "completion").await;
    *printer.lock().unwrap() = report("cancelled", "1", Value::Null);
    let cancelled = (
        "same.gcode",
        Some("1"),
        true,
        &["started", "paused", "stopped"][..],
    );
    until_jobs(&db, id, &[cancelled]).await;
    *printer.lock().unwrap() = report("printing", "2", json!(20));
    until_jobs(
        &db,
        id,
        &[cancelled, ("same.gcode", Some("2"), false, &["started"])],
    )
    .await;
    *printer.lock().unwrap() = report("error", "2", json!(20));
    let failed = (
        "same.gcode",
        Some("2"),
        true,
        &["started", "error", "failed"][..],
    );
    until_jobs(&db, id, &[cancelled, failed]).await;
    *printer.lock().unwrap() = report("printing", "3", json!(1));
    until_jobs(
        &db,
        id,
        &[
            cancelled,
            failed,
            ("same.gcode", Some("3"), false, &["started"]),
        ],
    )
    .await;
    assert_eq!(
        recorded(&db).await,
        vec![("1".into(), "acceptance".into(), first)]
    );
    change(&app, "first_flow").await;
    *printer.lock().unwrap() = report("complete", "3", Value::Null);
    wait_for_record(&db, "3", "completion").await;
    assert_eq!(recorded(&db).await.len(), 2);
}

#[tokio::test]
async fn terminal_flow_is_evidence_but_does_not_leak_to_a_replaced_job() {
    let db = common::database().await;
    let Bench { printer, id, .. } = bench(&db, report("printing", "1", json!(0))).await;
    until_jobs(&db, id, &[("same.gcode", Some("1"), false, &["started"])]).await;
    *printer.lock().unwrap() = report("printing", "2", json!(0.5));
    wait_for_record(&db, "2", "first_flow").await;
    *printer.lock().unwrap() = report("printing", "3", json!(0));
    until_jobs(
        &db,
        id,
        &[
            ("same.gcode", Some("1"), true, &["started"]),
            ("same.gcode", Some("2"), true, &["started"]),
            ("same.gcode", Some("3"), false, &["started"]),
        ],
    )
    .await;
    *printer.lock().unwrap() = report("cancelled", "3", json!(1));
    wait_for_record(&db, "3", "first_flow").await;
    assert_eq!(recorded(&db).await.len(), 2);
}

#[tokio::test]
async fn a_replayed_active_report_cannot_count_the_same_native_job_again() {
    let db = common::database().await;
    let Bench { printer, id, app } = bench(&db, report("printing", "1", json!(1))).await;
    let first = wait_for_record(&db, "1", "first_flow").await;
    *printer.lock().unwrap() = report("complete", "1", json!(5));
    until_jobs(
        &db,
        id,
        &[("same.gcode", Some("1"), true, &["started", "finished"])],
    )
    .await;
    *printer.lock().unwrap() = Print {
        file: "renamed.gcode",
        ..report("paused", "1", json!(1))
    };
    until_list(&app, |shown| shown[0]["job_state"] == "paused").await;
    *printer.lock().unwrap() = report("printing", "2", json!(1));
    let second = wait_for_record(&db, "2", "first_flow").await;
    assert_eq!(
        recorded(&db).await,
        vec![
            ("1".into(), "first_flow".into(), first),
            ("2".into(), "first_flow".into(), second)
        ]
    );
}

#[tokio::test]
async fn a_late_positive_counter_on_the_same_terminal_id_only_qualifies_once() {
    let db = common::database().await;
    let Bench { printer, id, .. } = bench(&db, report("printing", "1", json!(0))).await;
    until_jobs(&db, id, &[("same.gcode", Some("1"), false, &["started"])]).await;
    *printer.lock().unwrap() = report("cancelled", "1", Value::Null);
    until_jobs(
        &db,
        id,
        &[("same.gcode", Some("1"), true, &["started", "stopped"])],
    )
    .await;
    assert!(recorded(&db).await.is_empty());
    *printer.lock().unwrap() = report("cancelled", "1", json!(3));
    wait_for_record(&db, "1", "first_flow").await;
    assert_eq!(recorded(&db).await.len(), 1);
}
