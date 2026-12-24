use super::*;

async fn shared(app: &App, adapter: Router) -> Value {
    let address = listen(adapter.route(
        "/v1/models",
        get(|| async { Json(json!({"data":[{"id":"reader"}]})) }),
    ))
    .await;
    let form = json!({"kind":"openai_compatible","address":format!("{address}/v1"),
        "confirmed_host":address.trim_start_matches("http://")});
    body(
        browser(ADMIN)
            .post(format!("{}{PROVIDERS}", app.url))
            .json(&form),
        201,
    )
    .await
}

#[tokio::test]
async fn a_provider_edit_or_removal_cannot_outlive_admin_authority() -> sqlx::Result<()> {
    let app = app().await;
    let saved = shared(&app, Router::new()).await;
    let url = format!("{}{PROVIDERS}/{}", app.url, saved["id"].as_str().unwrap());
    let edit = json!({"address":saved["address"],"confirmed_host":saved["confirmed_host"],
        "revision":saved["updated_at"]});
    for request in [
        browser(ADMIN).put(&url).json(&edit),
        browser(ADMIN).delete(&url),
    ] {
        let mut lock = app.host.pool.begin().await?;
        sqlx::query("select id from ai_providers for update")
            .execute(&mut *lock)
            .await?;
        let response = revoke_while_blocked(&app, lock, request).await;
        assert_eq!(response.status(), 403);
        assert_eq!(response.headers()["x-filament-access"], "denied");
        app.active.store(true, Ordering::SeqCst);
        let list = body(browser(ADMIN).get(format!("{}{PROVIDERS}", app.url)), 200).await;
        assert_eq!(list["providers"][0], saved);
    }
    Ok(())
}

#[tokio::test]
async fn postgres_client_registration_waiting_on_storage_cannot_issue_a_secret_after_revocation()
-> sqlx::Result<()> {
    let app = app().await;
    // Only Postgres can confirm that the request is waiting on this table lock.
    let filament_service::Database::Postgres(pool) = &app.db.pool else {
        return Ok(());
    };
    let mut lock = pool.begin().await?;
    sqlx::query("lock table api_clients in share mode")
        .execute(&mut *lock)
        .await?;
    let request = browser(ADMIN)
        .post(format!("{}{CLIENTS}", app.url))
        .json(&json!({"name":"Pending","scopes":["spools:read"]}));
    let response = revoke_while_blocked(&app, lock, request).await;
    assert_eq!(response.status(), 403);
    let count: i64 = sqlx::query_scalar("select count(*) from api_clients")
        .fetch_one(pool)
        .await?;
    assert_eq!(count, 0);
    Ok(())
}

async fn reader(app: &App, adapter: Router) -> RequestBuilder {
    let provider = shared(app, adapter).await;
    let member = browser(MEMBER);
    let pick = json!({"preferred":{"provider":provider["id"],"model":"reader"}});
    expect(member.put(format!("{}{MODELS}", app.url)).json(&pick), 200).await;
    member
        .post(format!("{}/api/ai/invoices/read?model=preferred", app.url))
        .header(header::CONTENT_TYPE, "application/octet-stream")
        .body(b"\x89PNG\r\n\x1a\n fixture".as_slice())
}

#[tokio::test]
async fn revoking_during_the_model_lookup_keeps_the_file_local() -> sqlx::Result<()> {
    let app = app().await;
    let sent = Arc::new(AtomicBool::new(false));
    let seen = sent.clone();
    let adapter = Router::new().route(
        "/v1/chat/completions",
        post(move || async move {
            seen.store(true, Ordering::SeqCst);
            StatusCode::SERVICE_UNAVAILABLE
        }),
    );
    let request = reader(&app, adapter).await;
    let mut lock = app.host.pool.begin().await?;
    sqlx::query("lock table ai_model_choices in access exclusive mode")
        .execute(&mut *lock)
        .await?;
    let response = revoke_while_blocked(&app, lock, request).await;
    assert!(!sent.load(Ordering::SeqCst));
    assert_eq!(response.status(), 403);
    Ok(())
}

#[tokio::test]
async fn revoking_during_reading_withholds_the_answer_and_never_suggests_a_retry() {
    let app = app().await;
    let active = app.active.clone();
    let adapter = Router::new().route(
        "/v1/chat/completions",
        post(move || async move {
            active.store(false, Ordering::SeqCst);
            Json(json!({"choices":[{"message":{"content":"{\"purchase\":false}"}}]}))
        }),
    );
    let response = expect(reader(&app, adapter).await, 403).await;
    assert_eq!(response.headers()["x-filament-access"], "denied");
    assert!(response.bytes().await.unwrap().is_empty());
}
