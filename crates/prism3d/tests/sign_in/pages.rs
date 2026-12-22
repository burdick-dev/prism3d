use super::*;

#[tokio::test]
async fn printer_photo_pages_need_an_admin_even_in_an_open_workshop() {
    let db = common::database().await;
    let provider = common::test_provider();
    let member = common::session_cookie(&db.pool, provider.id).await;
    let admin = common::admin_cookie(&db.pool, provider.id).await;
    let options = Options {
        providers: vec![provider],
        workshop_index: Some("Timelapse shell".into()),
        ..Options::default()
    };
    let app = common::serve_with(&db.pool, options).await;
    for page in [
        "/timelapses".to_owned(),
        format!("/plate-check/{}", Uuid::new_v4()),
    ] {
        let path = format!("{}{page}", app.url);
        let guest = fetch(path.clone(), None).await;
        assert_eq!(guest.status(), 303);
        assert_eq!(location(&guest), format!("/login?next={page}"));
        assert_eq!(fetch(path.clone(), Some(&member)).await.status(), 403);
        let allowed = fetch(path, Some(&admin)).await;
        assert_eq!(allowed.status(), 200);
        assert_eq!(allowed.text().await.unwrap(), "Timelapse shell");
    }
    db.pool.close().await;
    assert_eq!(
        fetch(format!("{}/timelapses", app.url), Some(&admin))
            .await
            .status(),
        500
    );
}

#[tokio::test]
async fn the_fallback_workshop_escapes_printer_and_job_text_and_hides_it_after_locking() {
    let (db, app) = common::serve_with_database().await;
    let empty = fetch(app.url.clone(), None).await;
    assert_eq!(empty.status(), 200);
    assert!(
        empty
            .text()
            .await
            .unwrap()
            .contains("No printers connected.")
    );

    sqlx::query(
        "insert into printers (id, name, address, status, job_name, job_state)
         values ($1, 'A & B', 'http://127.0.0.1:9', 'connected', $2, 'printing'),
                ($3, 'Reserve', 'http://127.0.0.1:10', null, null, null)",
    )
    .bind(Uuid::new_v4())
    .bind(r#"<img src="plate">.gcode"#)
    .bind(Uuid::new_v4())
    .execute(&db.pool)
    .await
    .unwrap();
    let page = fetch(app.url.clone(), None).await;
    assert_eq!(page.status(), 200);
    let html = page.text().await.unwrap();
    assert!(html.contains("A &amp; B"));
    assert!(html.contains("connected · &lt;img src=&quot;plate&quot;&gt;.gcode (printing)"));
    assert!(!html.contains("<img"));
    assert!(html.contains("Reserve"));
    assert!(html.contains("unknown · No job"));
    assert!(!html.contains("No printers connected."));

    require_sign_in(&db.pool).await;
    let locked = fetch(app.url, None).await;
    assert_eq!(locked.status(), 303);
    assert_eq!(location(&locked), "/login?next=/");
    assert!(!locked.text().await.unwrap().contains("Reserve"));
}

#[tokio::test]
async fn a_built_workshop_checks_access_before_serving_the_index() {
    let db = common::database().await;
    let provider = common::test_provider();
    let cookie = common::session_cookie(&db.pool, provider.id).await;
    let index = "<div id=\"root\">Workshop shell</div>";
    let options = Options {
        providers: vec![provider],
        workshop_index: Some(index.into()),
        ..Options::default()
    };
    let app = common::serve_with(&db.pool, options).await;
    require_sign_in(&db.pool).await;
    let anonymous = fetch(app.url.clone(), None).await;
    assert_eq!(location(&anonymous), "/login?next=/");
    let signed_in = fetch(app.url.clone(), Some(&cookie)).await;
    assert_eq!(signed_in.status(), 200);
    assert_eq!(signed_in.text().await.unwrap(), index);

    db.pool.close().await;
    let unavailable = fetch(app.url, Some(&cookie)).await;
    assert_eq!(unavailable.status(), 500);
    assert!(!unavailable.text().await.unwrap().contains(index));
}
