use super::*;

async fn listed(app: &App) -> Vec<Value> {
    common::client()
        .get(format!("{}/api/printers", app.url))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap()
}

async fn create(app: &App, body: &Value) -> Uuid {
    let saved = add_printer(app, "", body).await;
    assert_eq!(saved.status(), 201);
    let saved: Value = saved.json().await.unwrap();
    serde_json::from_value(saved["id"].clone()).unwrap()
}

async fn assert_location_refused(response: reqwest::Response) {
    assert_eq!(response.status(), 422);
    assert_eq!(
        response.json::<Value>().await.unwrap(),
        json!({ "error": "location" })
    );
}

#[tokio::test]
async fn a_saved_generic_printer_without_a_location_lists_both_fields_as_null() {
    let db = common::database().await;
    let id = Uuid::new_v4();
    crate::machines_sql!(
        &db.pool,
        sqlx::query(
            "insert into printers (id, name, protocol, address, model)
             values ($1, 'Klipper', 'moonraker', 'http://127.0.0.1:9', 'other-moonraker')",
        )
        .bind(id),
        execute
    )
    .unwrap();
    let app = common::serve(&db).await;
    let printers = listed(&app).await;
    assert_eq!(printers.len(), 1);
    assert_eq!(printers[0]["id"], json!(id));
    assert_eq!(printers[0].get("location"), Some(&Value::Null));
    assert_eq!(printers[0]["model"].get("brand"), Some(&Value::Null));
}

#[tokio::test]
async fn revocation_during_the_printer_probe_prevents_enrollment() {
    let (db, app) = common::serve_with_database().await;
    let host_pool = db.host_pool.clone();
    let printer = moonraker_router(printer_fixture(false)).layer(axum::middleware::map_response(
        move |reply: axum::response::Response| {
            let host_pool = host_pool.clone();
            async move {
                sqlx::query("update profiles set access_version=access_version+1")
                    .execute(&host_pool)
                    .await
                    .unwrap();
                reply
            }
        },
    ));
    let address = common::serve_fake(printer).await;
    let response = add_printer(&app, "", &snapmaker(&address)).await;
    assert_eq!(response.status(), 403);
    assert_eq!(printers_with_address(&db.pool).await, 0);
}

#[tokio::test]
async fn adding_a_printer_lists_its_trimmed_location_and_catalog_brand() {
    let db = common::database().await;
    let moonraker = fake_moonraker(false).await;
    let app = common::serve(&db).await;
    let mut body = snapmaker(&moonraker.address);
    let location = "é".repeat(80);
    body["location"] = json!(format!(" \t{location}  "));
    let id = create(&app, &body).await;

    let printers = listed(&app).await;
    assert_eq!(printers.len(), 1);
    assert_eq!(printers[0]["id"], json!(id));
    assert_eq!(printers[0]["location"], location);
    assert_eq!(printers[0]["model"]["brand"], "Snapmaker");
}

#[tokio::test]
async fn an_overlong_location_prevents_adding_a_printer() {
    let db = common::database().await;
    let moonraker = fake_moonraker(false).await;
    let app = common::serve(&db).await;
    let mut body = snapmaker(&moonraker.address);
    body["location"] = json!("x".repeat(81));

    assert_location_refused(add_printer(&app, "", &body).await).await;
    assert_eq!(printers_with_address(&db.pool).await, 0);
}

#[tokio::test]
async fn editing_a_location_sets_preserves_and_clears_it_without_reconnecting() {
    let db = common::database().await;
    let moonraker = fake_moonraker(false).await;
    let app = common::serve(&db).await;
    let id = create(&app, &snapmaker(&moonraker.address)).await;

    // Edit the saved printer with no session running. A metadata write must not start one.
    app.state.printer.sessions().stop(id);
    let probes = moonraker.probes.load(Ordering::Relaxed);
    let mut body = edit_body("Snapmaker", &moonraker.address);
    body["location"] = json!(" \tUpstairs  ");
    assert_eq!(edit(&app, id, &body).await.status(), 204);
    assert_eq!(listed(&app).await[0]["location"], "Upstairs");
    assert_eq!(moonraker.probes.load(Ordering::Relaxed), probes);
    assert!(!app.state.printer.sessions().is_watching(id));

    assert_eq!(
        edit(&app, id, &edit_body("Renamed", &moonraker.address))
            .await
            .status(),
        204
    );
    assert_eq!(listed(&app).await[0]["location"], "Upstairs");

    for cleared in [json!(""), json!(" \t\n "), Value::Null] {
        body["location"] = json!("Bench");
        assert_eq!(edit(&app, id, &body).await.status(), 204);
        assert_eq!(listed(&app).await[0]["location"], "Bench");
        body["location"] = cleared;
        assert_eq!(edit(&app, id, &body).await.status(), 204);
        assert_eq!(listed(&app).await[0].get("location"), Some(&Value::Null));
    }
}

#[tokio::test]
async fn an_overlong_location_prevents_the_entire_printer_edit() {
    let db = common::database().await;
    let Saved { app, moonraker, id } = saved_printer(&db).await;
    let mut body = edit_body("Renamed", &moonraker);
    body["location"] = json!("x".repeat(81));

    assert_location_refused(edit(&app, id, &body).await).await;
    let printers = listed(&app).await;
    assert_eq!(printers[0]["name"], "U1");
    assert_eq!(printers[0].get("location"), Some(&Value::Null));
}
