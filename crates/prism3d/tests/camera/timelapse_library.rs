//! Exercise the equipment boundary and the stored library without a live capture worker.
use super::*;
use crate::machines_sql;

const VIDEO: &[u8] = b"0123456789";

fn endpoint(app: &App) -> String {
    format!("{}/api/printers/timelapses", app.url)
}

async fn send(request: reqwest::RequestBuilder, status: u16) -> reqwest::Response {
    let response = request.send().await.unwrap();
    assert_eq!(response.status().as_u16(), status, "{}", response.url());
    assert_eq!(response.headers()["cache-control"], "private, no-store");
    response
}

async fn library(app: &App) -> Value {
    send(common::client().get(endpoint(app)), 200)
        .await
        .json()
        .await
        .unwrap()
}

fn settings(app: &App, printers: Value) -> reqwest::RequestBuilder {
    common::client()
        .put(format!("{}/settings", endpoint(app)))
        .json(&json!({"printers":printers}))
}

async fn clip(db: &common::Database, printer: Uuid, state: &str) -> Uuid {
    timelapses::StoredClip {
        printer,
        printer_name: "Original printer",
        name: "Vase",
        state,
        job_ended: true,
        video: (state == "ready").then_some(VIDEO),
        duration: None,
    }
    .insert(db)
    .await
    .0
}

async fn render(db: &common::Database, clip: Uuid, state: &str) -> Uuid {
    let id = Uuid::new_v4();
    machines_sql!(
        &db.pool,
        sqlx::query(
            "insert into timelapse_renders (id, clip_id, state, progress)
             values ($1, $2, $3, 35)",
        )
        .bind(id)
        .bind(clip)
        .bind(state),
        execute
    )
    .unwrap();
    id
}

#[tokio::test]
async fn guests_and_members_cannot_see_play_configure_or_delete_workshop_clips() {
    let db = common::database().await;
    let (app, printer) = bambu_printer(&db, "bambu-h3c", 9).await;
    let id = clip(&db, printer, "ready").await;
    let before = library(&app).await;
    let member = common::session_cookie(&db.host_pool, common::test_provider().id).await;
    for required in [false, true] {
        sqlx::query("update sign_in_policy set required = $1")
            .bind(required)
            .execute(&db.host_pool)
            .await
            .unwrap();
        for (cookie, status) in [("unrelated=guest", 401), (member.as_str(), 403)] {
            assert_denied(&app, printer, id, cookie, status).await;
        }
        assert_eq!(library(&app).await, before);
    }
}

async fn assert_denied(app: &App, printer: Uuid, id: Uuid, cookie: &str, status: u16) {
    let client = common::client();
    let url = endpoint(app);
    for request in [
        client.get(&url),
        client.get(format!("{url}/{id}/video?download=true")),
        settings(app, json!([{"id":printer, "mode":"layers"}])),
        client.delete(format!("{url}/{id}")),
    ] {
        let denied = send(request.header("Cookie", cookie), status).await;
        assert!(denied.bytes().await.unwrap().is_empty());
    }
}

#[tokio::test]
async fn only_saved_shared_printers_have_capture_settings_and_the_batch_is_atomic() {
    let db = common::database().await;
    let (app, bambu) = bambu_printer(&db, "bambu-h3c", 9).await;
    let other = Uuid::new_v4();
    machines_sql!(
        &db.pool,
        sqlx::query(
            "insert into printers (id, name, address, model)
             values ($1, 'U1', 'http://127.0.0.1:9', 'snapmaker-u1')",
        )
        .bind(other),
        execute
    )
    .unwrap();
    let unsaved = overlay_tokens::unsaved_printer(&db).await;
    let private = overlay_tokens::private_printer(&db).await;
    let mut expected = json!({"clips": [], "printers":[
        {"id":bambu, "name":"H3C", "bambu":true, "mode":"off"},
        {"id":other, "name":"U1", "bambu":false, "mode":"off"}
    ]});
    assert_eq!(library(&app).await, expected);
    let valid = json!([{"id":other, "mode":"layers", "expected":"off"}, {"id":bambu, "mode":"bambu", "expected":"off"}]);
    send(settings(&app, valid.clone()), 204).await;
    send(settings(&app, valid), 409).await;
    expected["printers"][0]["mode"] = json!("bambu");
    expected["printers"][1]["mode"] = json!("layers");
    assert_eq!(library(&app).await, expected);

    for (id, mode, code) in [
        (other, "bambu", "bambu_only"),
        (bambu, "layers", "duplicate_printer"),
        (other, "private-input", "mode"),
        (private, "layers", "printer_not_found"),
        (unsaved, "layers", "printer_not_found"),
        (Uuid::new_v4(), "layers", "printer_not_found"),
    ] {
        let batch = json!([{"id":bambu, "mode":"off", "expected":"bambu"}, {"id":id, "mode":mode,"expected":"layers"}]);
        let response = send(settings(&app, batch), 422).await;
        assert_eq!(
            response.json::<Value>().await.unwrap(),
            json!({"error":code})
        );
        assert_eq!(library(&app).await, expected);
    }
    for invalid in [
        json!([]),
        json!([{"id":"private-input", "mode":"off"}]),
        json!([{"id":bambu, "mode":"off", "secret":"private-input"}]),
    ] {
        let response = send(settings(&app, invalid), 422).await;
        assert_eq!(
            response.json::<Value>().await.unwrap(),
            json!({"error":"printers"})
        );
    }
    send(
        settings(&app, json!([{"id":bambu, "mode":"off","expected":"bambu"}])),
        204,
    )
    .await;
    expected["printers"][0]["mode"] = json!("off");
    assert_eq!(library(&app).await, expected);
}

#[tokio::test]
async fn the_library_projects_public_metadata_and_keeps_historical_printer_names() {
    let db = common::database().await;
    let (app, printer) = bambu_printer(&db, "bambu-h3c", 9).await;
    let ready = clip(&db, printer, "ready").await;
    let review = clip(&db, printer, "review").await;
    machines_sql!(
        &db.pool,
        sqlx::query("update timelapses set revision=id"),
        execute
    )
    .unwrap();
    let render = render(&db, ready, "failed").await;
    machines_sql!(
        &db.pool,
        |timestamp| sqlx::query(
            "update timelapses set created_at = $2, layers = 120, duration = 4.5 where id = $1",
        )
        .bind(ready)
        .bind(timestamp(
            chrono::DateTime::from_timestamp(1_700_000_000, 250_000_000).unwrap()
        )),
        execute
    )
    .unwrap();
    machines_sql!(
        &db.pool,
        |timestamp| sqlx::query(
            "update timelapses set created_at = $3, kind = 'bambu',
                    choices = $2, error = 'choose_file' where id = $1",
        )
        .bind(review)
        .bind(json!([
            {"id":"one", "name":"1.mp4", "size":100, "modified":42},
            {"id":"two", "name":"2.mp4", "size":200, "modified":43}
        ]))
        .bind(timestamp(
            chrono::DateTime::from_timestamp(1_700_000_001, 0).unwrap()
        )),
        execute
    )
    .unwrap();
    machines_sql!(
        &db.pool,
        sqlx::query("update timelapse_renders set error = 'encode_failed' where id = $1")
            .bind(render),
        execute
    )
    .unwrap();
    assert_eq!(
        library(&app).await,
        json!({
            "printers":[{"id":printer, "name":"H3C", "bambu":true, "mode":"off"}],
            "clips":[
                {"id":review, "revision":review, "incomplete":false,"printer_id":printer, "printer_name":"Original printer",
                 "name":"Vase", "kind":"bambu", "created_at":1700000001.0,
                 "layers":null, "duration":null, "state":"review", "error":"choose_file",
                 "choices":[{"id":"one","name":"1.mp4"},{"id":"two","name":"2.mp4"}],
                 "render":null},
                {"id":ready, "revision":ready, "incomplete":false,"printer_id":printer, "printer_name":"Original printer",
                 "name":"Vase", "kind":"layers", "created_at":1700000000.25,
                 "layers":120, "duration":4.5, "state":"ready", "error":null, "choices":[],
                 "render":{"id":render, "progress":35, "state":"failed","error":"encode_failed"}}
            ]
        })
    );
}

#[tokio::test]
async fn playback_and_download_use_safe_mp4_headers_and_only_serve_ready_video() {
    let db = common::database().await;
    let (app, printer) = bambu_printer(&db, "bambu-h3c", 9).await;
    let id = clip(&db, printer, "ready").await;
    machines_sql!(
        &db.pool,
        sqlx::query("update timelapses set name = $2 where id = $1")
            .bind(id)
            .bind("../private\\\".txt\r\nX-Injected: true"),
        execute
    )
    .unwrap();
    let client = common::client();
    let url = endpoint(&app);
    let video = format!("{url}/{id}/video");
    for (query, disposition) in [("", "inline"), ("?download=true", "attachment")] {
        let response = send(client.get(format!("{video}{query}")), 200).await;
        let headers = response.headers();
        assert_eq!(headers["content-type"], "video/mp4");
        assert_eq!(headers["x-content-type-options"], "nosniff");
        assert_eq!(headers["accept-ranges"], "bytes");
        assert_eq!(headers["content-length"], "10");
        assert_eq!(
            headers["content-disposition"],
            format!("{disposition}; filename=\"timelapse-{id}.mp4\"")
        );
        assert!(!headers.contains_key("x-injected"));
        assert!(!headers.contains_key("content-range"));
        assert_eq!(response.bytes().await.unwrap().as_ref(), VIDEO);
    }
    let head = send(client.head(&video), 200).await;
    assert_eq!(head.headers()["content-length"], "10");
    assert!(head.bytes().await.unwrap().is_empty());
    let failed = clip(&db, printer, "failed").await;
    for missing in [failed, Uuid::new_v4()] {
        send(client.get(format!("{url}/{missing}/video")), 404).await;
    }
    for request in [
        client.get(format!("{url}/private-input/video")),
        client.delete(format!("{url}/private-input")),
        client.get(format!("{video}?download=private-input")),
        client
            .put(format!("{url}/settings"))
            .header("content-type", "application/json")
            .body("{private-input"),
    ] {
        assert!(send(request, 400).await.bytes().await.unwrap().is_empty());
    }
}

#[tokio::test]
async fn single_byte_ranges_support_seeks_suffixes_and_unsatisfiable_requests() {
    let db = common::database().await;
    let (app, printer) = bambu_printer(&db, "bambu-h3c", 9).await;
    let id = clip(&db, printer, "ready").await;
    let video = format!("{}/{id}/video", endpoint(&app));
    let client = common::client();
    let range = |value: &str| client.get(&video).header("Range", value);
    for (request, first, last) in [
        ("bytes=0-0", 0, 0),
        ("bytes=2-5", 2, 5),
        ("bytes=6-", 6, 9),
        ("bytes=-3", 7, 9),
        ("bytes=-100", 0, 9),
        ("bytes=8-999999999999999999999", 8, 9),
    ] {
        let response = send(range(request), 206).await;
        assert_eq!(response.headers()["content-type"], "video/mp4");
        assert_eq!(response.headers()["accept-ranges"], "bytes");
        assert_eq!(
            response.headers()["content-range"],
            format!("bytes {first}-{last}/10")
        );
        assert_eq!(response.content_length(), Some((last - first + 1) as u64));
        assert_eq!(
            response.bytes().await.unwrap().as_ref(),
            &VIDEO[first..=last]
        );
    }
    for invalid in [
        "bytes=10-",
        "bytes=8-2",
        "bytes=-0",
        "bytes=-",
        "bytes=+2-4",
        "bytes=999999999999999999999-",
        "bytes=0-2,4-6",
        "pages=0-1",
        "invalid",
    ] {
        let response = send(range(invalid), 416).await;
        assert_eq!(response.headers()["content-range"], "bytes */10");
        assert!(response.bytes().await.unwrap().is_empty());
    }
    send(range("bytes=0-1").header("Range", "bytes=4-6"), 416).await;
    let changed = send(range("bytes=0-1").header("If-Range", "\"old\""), 200).await;
    assert_eq!(changed.bytes().await.unwrap().as_ref(), VIDEO);
}

pub(super) async fn replace_video(db: &common::Database, id: Uuid, video: &[u8]) -> Uuid {
    let revision = Uuid::new_v4();
    let affected = machines_sql!(
        &db.pool,
        sqlx::query("update timelapses set video = $2, revision = $3 where id = $1")
            .bind(id)
            .bind(video)
            .bind(revision),
        execute
    )
    .unwrap();
    assert_eq!(affected, 1);
    revision
}

#[tokio::test]
async fn versioned_playback_rejects_a_same_size_replacement_even_for_head_and_seeks() {
    let db = common::database().await;
    let (app, printer) = bambu_printer(&db, "bambu-h3c", 9).await;
    let id = clip(&db, printer, "ready").await;
    let client = common::client();
    let video = format!("{}/{id}/video", endpoint(&app));
    let listed = library(&app).await;
    let revision = listed["clips"][0]["revision"].as_str().unwrap();
    let original = format!("{video}?revision={revision}");
    send(client.head(&original), 200).await;
    let current = replace_video(&db, id, b"9876543210").await;
    for request in [
        client.head(&original),
        client.get(&original),
        client.get(&original).header("Range", "bytes=2-3"),
    ] {
        send(request, 409).await;
    }
    send(client.get(format!("{video}?revision=private")), 400).await;
    let updated = send(client.get(format!("{video}?revision={current}")), 200).await;
    assert_eq!(updated.bytes().await.unwrap().as_ref(), b"9876543210");
}

#[tokio::test]
async fn large_playback_and_download_preserve_bytes_across_chunk_boundaries() {
    let db = common::database().await;
    let (app, printer) = bambu_printer(&db, "bambu-h3c", 9).await;
    let id = clip(&db, printer, "ready").await;
    let bytes: Vec<_> = (0u8..251).cycle().take(1024 * 1024 + 111).collect();
    let revision = replace_video(&db, id, &bytes).await;
    let video = format!("{}/{id}/video?revision={revision}", endpoint(&app));
    let client = common::client();
    let full = send(client.get(&video), 200).await;
    assert_eq!(full.content_length(), Some(bytes.len() as u64));
    assert!(full.bytes().await.unwrap().as_ref() == bytes.as_slice());

    let end = bytes.len() - 9;
    let expected = &bytes[31..=end];
    let download = client
        .get(format!("{video}&download=true"))
        .header("Range", format!("bytes=31-{end}"));
    let partial = send(download, 206).await;
    assert_eq!(
        partial.headers()["content-disposition"],
        format!("attachment; filename=\"timelapse-{id}.mp4\"")
    );
    assert_eq!(
        partial.headers()["content-range"],
        format!("bytes 31-{end}/{}", bytes.len())
    );
    assert_eq!(partial.content_length(), Some(expected.len() as u64));
    assert!(partial.bytes().await.unwrap().as_ref() == expected);
}

#[tokio::test]
async fn streamed_playback_fails_if_a_later_chunk_is_deleted_or_replaced() {
    use axum::{body::Body, http::Request};
    use tower::ServiceExt;

    let db = common::database().await;
    let (app, printer) = bambu_printer(&db, "bambu-h3c", 9).await;
    let cookie = common::admin_cookie(&db.host_pool, common::test_provider().id).await;
    let router = app.router();
    let bytes = vec![7; 1024 * 1024 + 10];
    for delete in [false, true] {
        let id = clip(&db, printer, "ready").await;
        let revision = replace_video(&db, id, &bytes).await;
        let path = format!("/api/printers/timelapses/{id}/video?revision={revision}");
        let mut request = Request::get(path).header("Cookie", cookie.as_str());
        if delete {
            request = request.header("Range", "bytes=9-");
        }
        // Poll the response directly so the server can't read ahead into a TCP buffer.
        let response = router
            .clone()
            .oneshot(request.body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), if delete { 206 } else { 200 });
        let mut chunks = response.into_body().into_data_stream();
        let first = chunks.next().await.unwrap().unwrap();
        assert_eq!(first.len(), 512 * 1024);
        if delete {
            machines_sql!(
                &db.pool,
                sqlx::query("delete from timelapses where id = $1").bind(id),
                execute
            )
            .unwrap();
        } else {
            replace_video(&db, id, &vec![8; bytes.len()]).await;
        }
        assert!(matches!(chunks.next().await, Some(Err(_))));
    }
}

#[tokio::test]
async fn deletion_waits_for_capture_and_render_but_allows_failed_or_finished_work() {
    let db = common::database().await;
    let (app, printer) = bambu_printer(&db, "bambu-h3c", 9).await;
    let client = common::client();
    let remove = |id| client.delete(format!("{}/{id}", endpoint(&app)));
    let capturing = clip(&db, printer, "capturing").await;
    let processing = clip(&db, printer, "processing").await;
    let ready = clip(&db, printer, "ready").await;
    let queued = clip(&db, printer, "ready").await;
    render(&db, ready, "running").await;
    render(&db, queued, "queued").await;
    let before = library(&app).await;
    for id in [capturing, processing, ready, queued] {
        let response = send(remove(id), 409).await;
        assert_eq!(
            response.json::<Value>().await.unwrap(),
            json!({"error":"timelapse_busy"})
        );
    }
    assert_eq!(library(&app).await, before);
    machines_sql!(
        &db.pool,
        sqlx::query("update timelapse_renders set state = 'failed' where clip_id = $1").bind(ready),
        execute
    )
    .unwrap();
    send(remove(ready), 204).await;
    send(remove(ready), 404).await;
    send(client.get(format!("{}/{ready}/video", endpoint(&app))), 404).await;
    let failed = clip(&db, printer, "failed").await;
    send(remove(failed), 204).await;
    assert_eq!(library(&app).await["clips"].as_array().unwrap().len(), 3);
    let counts: (i64, i64) = machines_sql!(
        &db.pool,
        sqlx::query_as(
            "select (select count(*) from jobs), (select count(*) from timelapse_renders)"
        ),
        fetch_one
    )
    .unwrap();
    assert_eq!(counts, (5, 1));
}

#[tokio::test]
async fn deletion_sees_a_render_queued_while_waiting_for_the_clip() {
    let db = common::database().await;
    let (app, printer) = bambu_printer(&db, "bambu-h3c", 9).await;
    let id = clip(&db, printer, "ready").await;
    let request = common::client().delete(format!("{}/{id}", endpoint(&app)));
    within(Duration::from_secs(5), async {
        match &db.pool {
            printer_service::database::Pool::Postgres(pool) => {
                let mut tx = pool.begin().await.unwrap();
                sqlx::query("select id from timelapses where id = $1 for update")
                    .bind(id)
                    .execute(&mut *tx)
                    .await
                    .unwrap();
                tokio::join!(send(request, 409), enqueue_behind_pg_lock(tx, id));
            }
            printer_service::database::Pool::Sqlite(pool) => {
                let mut tx = pool.begin_with("BEGIN IMMEDIATE").await.unwrap();
                sqlx::query(QUEUE_RENDER)
                    .bind(Uuid::new_v4())
                    .bind(id)
                    .execute(&mut *tx)
                    .await
                    .unwrap();
                tokio::join!(send(request, 409), commit_when_admitted(tx, &db.host_pool));
            }
        }
    })
    .await;
    assert_eq!(library(&app).await["clips"][0]["render"]["state"], "queued");
}

const QUEUE_RENDER: &str =
    "insert into timelapse_renders (id, clip_id, state) values ($1, $2, 'queued')";

async fn commit_when_admitted(tx: sqlx::SqliteTransaction<'_>, host: &sqlx::PgPool) {
    wait_for_admin_write(host).await;
    tx.commit().await.unwrap();
}

async fn enqueue_behind_pg_lock(mut tx: sqlx::PgTransaction<'_>, id: Uuid) {
    while !sqlx::query_scalar::<_, bool>(
        "select exists(select from pg_locks
         where database = (select oid from pg_database where datname = current_database())
           and relation = 'timelapses'::regclass and pg_backend_pid() = any(pg_blocking_pids(pid)))",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap()
    {
        tokio::task::yield_now().await;
    }
    sqlx::query(QUEUE_RENDER)
        .bind(Uuid::new_v4())
        .bind(id)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
}
