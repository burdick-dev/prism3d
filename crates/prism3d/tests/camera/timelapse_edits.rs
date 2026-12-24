//! The HTTP fixture has no encoder. A successful render request must leave a
//! complete, cancellable job for a worker and the original video untouched.
use super::*;
use crate::machines_sql;
use reqwest::RequestBuilder;
use reqwest::multipart::{Form, Part};

const HEADER: &str = "X-Prism3D-Timelapse";
const REVISION: &str = "X-Prism3D-Timelapse-Revision";
const EDIT: [(&str, &str); 5] = [
    ("start", "0.25"),
    ("end", "8.75"),
    ("speed", "1.5"),
    ("volume", "65"),
    ("replace", "true"),
];
const WAV: &[u8] = b"RIFF\x26\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x40\x1f\0\0\x40\x1f\0\0\x01\0\x08\0data\x02\0\0\0\x80\x80";

async fn clip(db: &common::Database) -> (Uuid, Uuid) {
    timelapses::StoredClip {
        printer: Uuid::new_v4(),
        printer_name: "Studio",
        name: "Gear",
        state: "ready",
        job_ended: true,
        video: Some(b"original"),
        duration: Some(10.0),
    }
    .insert(db)
    .await
}

fn form(fields: &[(&'static str, &'static str)]) -> Form {
    fields
        .iter()
        .fold(Form::new(), |form, &(name, value)| form.text(name, value))
}

fn upload(app: &App, clip: Uuid) -> RequestBuilder {
    common::client().post(format!("{}/api/printers/timelapses/{clip}/render", app.url))
}

fn render(app: &App, clip: Uuid, revision: Uuid, form: Form) -> RequestBuilder {
    upload(app, clip)
        .header(HEADER, "1")
        .header(REVISION, revision.to_string())
        .multipart(form)
}

fn cancel(app: &App, clip: Uuid, render: Uuid) -> RequestBuilder {
    common::client()
        .post(format!("{}/api/printers/timelapses/{clip}/cancel", app.url))
        .json(&json!({ "render_id": render }))
}

async fn status(request: RequestBuilder) -> u16 {
    request.send().await.unwrap().status().as_u16()
}

async fn render_id(db: &common::Database, clip: Uuid) -> Option<Uuid> {
    machines_sql!(
        &db.pool,
        sqlx::query_scalar("select id from timelapse_renders where clip_id = $1").bind(clip),
        fetch_optional
    )
    .unwrap()
}

#[tokio::test]
async fn queues_the_exact_edit_and_music_without_replacing_the_source() {
    let (db, app) = common::serve_with_database().await;
    let (id, revision) = clip(&db).await;
    let song = Part::bytes(WAV)
        .file_name("song.wav")
        .mime_str("audio/wav")
        .unwrap();
    let request = render(&app, id, revision, form(&EDIT).part("music", song));
    assert_eq!(status(request).await, 202);
    let saved = machines_sql!(
        &db.pool,
        sqlx::query_as::<
            _,
            (
                String,
                i32,
                f64,
                f64,
                f64,
                i32,
                bool,
                Option<String>,
                Vec<u8>,
                Vec<u8>
            ),
        >(
            "select r.state, r.progress, r.start_seconds, r.end_seconds, r.speed,
                    r.volume, r.replace_original, r.error, r.music, t.video
             from timelapse_renders r join timelapses t on t.id = r.clip_id where t.id = $1",
        )
        .bind(id),
        fetch_one
    )
    .unwrap();
    let (state, progress, start, end, speed, volume, replace, error, music, original) = saved;
    assert_eq!(
        (
            state.as_str(),
            progress,
            start,
            end,
            speed,
            volume,
            replace,
            error
        ),
        ("queued", 0, 0.25, 8.75, 1.5, 65, true, None)
    );
    assert_eq!(music, WAV);
    assert_eq!(original, b"original");
}

#[tokio::test]
async fn accepts_each_speed_and_clamps_rounding_only_at_the_end() {
    let (db, app) = common::serve_with_database().await;
    for speed in [".5", "1", "1.5", "2", "4"] {
        let (id, revision) = clip(&db).await;
        let edit = form(&[
            ("start", "0"),
            ("end", "10.004"),
            ("speed", speed),
            ("volume", "0"),
            ("replace", "false"),
        ]);
        assert_eq!(status(render(&app, id, revision, edit)).await, 202);
        let saved: (f64, f64, f64, i32, bool, Option<Vec<u8>>) = machines_sql!(
            &db.pool,
            sqlx::query_as(
                "select start_seconds, end_seconds, speed, volume, replace_original, music
                 from timelapse_renders where clip_id = $1",
            )
            .bind(id),
            fetch_one
        )
        .unwrap();
        assert_eq!(saved, (0.0, 10.0, speed.parse().unwrap(), 0, false, None));
    }
}

#[tokio::test]
async fn cross_site_forms_and_malformed_uploads_never_queue() {
    let (db, app) = common::serve_with_database().await;
    let (id, revision) = clip(&db).await;
    for request in [upload(&app, id), upload(&app, id).header(HEADER, "0")] {
        assert_eq!(status(request.multipart(form(&EDIT))).await, 403);
    }
    let json = upload(&app, id)
        .header(HEADER, "1")
        .header(REVISION, revision.to_string())
        .json(&json!({}));
    assert_eq!(status(json).await, 400);
    let broken = upload(&app, id)
        .header(HEADER, "1")
        .header(REVISION, revision.to_string())
        .header("content-type", "multipart/form-data; boundary=missing")
        .body("private song");
    let response = broken.send().await.unwrap();
    assert_eq!(response.status(), 400);
    assert!(response.bytes().await.unwrap().is_empty());
    assert_eq!(render_id(&db, id).await, None);
}

#[tokio::test]
async fn requires_one_revision_and_rejects_an_equal_duration_replacement() {
    let (db, app) = common::serve_with_database().await;
    let (id, original) = clip(&db).await;
    let post = || upload(&app, id).header(HEADER, "1");
    for request in [
        post(),
        post().header(REVISION, "private"),
        post()
            .header(REVISION, original.to_string())
            .header(REVISION, Uuid::new_v4().to_string()),
    ] {
        let response = request.multipart(form(&EDIT)).send().await.unwrap();
        assert_eq!(response.status(), 412);
        assert!(response.bytes().await.unwrap().is_empty());
    }
    let draft = render(&app, id, original, form(&EDIT));
    let current = timelapse_library::replace_video(&db, id, b"replaced").await;
    let stale = draft.send().await.unwrap();
    assert_eq!(stale.status(), 409);
    assert_eq!(
        stale.json::<Value>().await.unwrap(),
        json!({"error":"clip_changed"})
    );
    assert_eq!(render_id(&db, id).await, None);
    assert_eq!(status(render(&app, id, current, form(&EDIT))).await, 202);
}

#[tokio::test]
async fn rejects_missing_duplicate_and_invalid_controls_without_echoing_them() {
    let (db, app) = common::serve_with_database().await;
    let (id, revision) = clip(&db).await;
    for fields in [
        form(&EDIT[..4]),
        form(&EDIT).text("replace", "false"),
        form(&EDIT).text("extra", "private"),
        form(&EDIT).text("music", "not a song"),
    ] {
        assert_eq!(status(render(&app, id, revision, fields)).await, 422);
    }
    for (name, invalid) in [
        ("start", "-1"),
        ("start", "NaN"),
        ("start", "8.75"),
        ("start", "9"),
        ("end", "NaN"),
        ("end", "inf"),
        ("end", "10.25"),
        ("speed", "3"),
        ("speed", "private"),
        ("volume", "-1"),
        ("volume", "101"),
        ("volume", "5.5"),
        ("replace", "1"),
    ] {
        let mut fields = EDIT;
        fields.iter_mut().find(|f| f.0 == name).unwrap().1 = invalid;
        let response = render(&app, id, revision, form(&fields))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), 422, "{name}: {invalid}");
        assert!(!response.text().await.unwrap().contains("private")); // allow-text-assert: proves the refused input is absent from the answer
    }
    assert_eq!(render_id(&db, id).await, None);
}

#[tokio::test]
async fn music_is_identified_from_bytes_and_limited_separately_from_framing() {
    let (db, app) = common::serve_with_database().await;
    let (id, revision) = clip(&db).await;
    let upload_song = |bytes: Vec<u8>| {
        let song = Part::bytes(bytes)
            .file_name("private.mp3")
            .mime_str("audio/mpeg")
            .unwrap();
        render(&app, id, revision, form(&EDIT).part("music", song))
    };
    for bad in [
        b"RIFF\0\0\0\0WEBP".as_slice(),
        b"ID3",
        b"ID3\x04\0\0\xff\0\0\0",
        b"\xff\xf1\x50\x80\0",
        b"\xff\xfb\x90\x64",
    ] {
        let response = upload_song(bad.to_vec()).send().await.unwrap();
        assert_eq!(response.status(), 422);
        assert_eq!(
            response.json::<Value>().await.unwrap(),
            json!({"error":"music"})
        );
    }
    let mut frame = b"\xff\xfb\x90\x64".to_vec();
    frame.resize(417, 0);
    assert_eq!(status(upload_song(frame)).await, 202);
    let render = render_id(&db, id).await.unwrap();
    assert_eq!(status(cancel(&app, id, render)).await, 204);
    let mut mp3 = b"ID3\x04\0\0\0\0\0\x02\0\0\xff\xfb\x90\x64".to_vec();
    mp3.resize(16 * 1024 * 1024, 0);
    let mut oversized = mp3.clone();
    oversized.push(0);
    assert_eq!(status(upload_song(oversized)).await, 413);
    assert_eq!(status(upload_song(mp3)).await, 202);
    let size: i32 = machines_sql!(
        &db.pool,
        sqlx::query_scalar("select octet_length(music) from timelapse_renders"),
        fetch_one
    )
    .unwrap();
    assert_eq!(size, 16 * 1024 * 1024);
}

#[tokio::test]
async fn refuses_missing_unready_and_shortened_sources() {
    let (db, app) = common::serve_with_database().await;
    let (id, revision) = clip(&db).await;
    let missing = render(&app, Uuid::new_v4(), revision, form(&EDIT));
    assert_eq!(status(missing).await, 404);
    let url = format!("{}/api/printers/timelapses/private", app.url);
    let client = common::client();
    let malformed = client
        .post(format!("{url}/render"))
        .header(HEADER, "1")
        .header(REVISION, revision.to_string())
        .multipart(form(&EDIT));
    let cancel = client
        .post(format!("{url}/cancel"))
        .json(&json!({"render_id": id}));
    for request in [malformed, cancel] {
        let response = request.send().await.unwrap();
        assert_eq!(response.status(), 400);
        assert!(response.bytes().await.unwrap().is_empty());
    }
    machines_sql!(
        &db.pool,
        sqlx::query("update timelapses set duration = 5 where id = $1").bind(id),
        execute
    )
    .unwrap();
    assert_eq!(status(render(&app, id, revision, form(&EDIT))).await, 422);
    machines_sql!(
        &db.pool,
        sqlx::query(
            "update timelapses set state = 'failed', duration = null, video = null where id = $1",
        )
        .bind(id),
        execute
    )
    .unwrap();
    assert_eq!(status(render(&app, id, revision, form(&EDIT))).await, 409);
    assert_eq!(render_id(&db, id).await, None);
}

#[tokio::test]
async fn only_one_render_wins_and_cancellation_requires_both_identifiers() {
    let (db, app) = common::serve_with_database().await;
    let (id, revision) = clip(&db).await;
    let (other, other_revision) = clip(&db).await;
    let attempts = tokio::join!(
        status(render(&app, id, revision, form(&EDIT))),
        status(render(&app, id, revision, form(&EDIT))),
    );
    assert!(matches!(attempts, (202, 409) | (409, 202)), "{attempts:?}");
    let another = || render(&app, other, other_revision, form(&EDIT));
    assert_eq!(status(another()).await, 202);
    let queued = render_id(&db, id).await.unwrap();
    let running = render_id(&db, other).await.unwrap();
    machines_sql!(
        &db.pool,
        sqlx::query("update timelapse_renders set state = 'running' where id = $1").bind(running),
        execute
    )
    .unwrap();
    assert_eq!(status(another()).await, 409);
    assert_eq!(status(cancel(&app, id, running)).await, 404);
    assert_eq!(status(cancel(&app, id, Uuid::new_v4())).await, 404);
    assert_eq!(render_id(&db, id).await, Some(queued));
    assert_eq!(render_id(&db, other).await, Some(running));
    assert_eq!(status(cancel(&app, id, queued)).await, 204);
    assert_eq!(status(cancel(&app, id, queued)).await, 404);
    assert_eq!(status(cancel(&app, other, running)).await, 204);
    assert_eq!(render_id(&db, id).await, None);
    assert_eq!(render_id(&db, other).await, None);
}

#[tokio::test]
async fn retry_replaces_only_a_failure_and_an_old_cancel_cannot_remove_it() {
    let (db, app) = common::serve_with_database().await;
    let (id, revision) = clip(&db).await;
    assert_eq!(status(render(&app, id, revision, form(&EDIT))).await, 202);
    let failed = render_id(&db, id).await.unwrap();
    machines_sql!(
        &db.pool,
        sqlx::query(
            "update timelapse_renders set state = 'failed', progress = 15, error = 'audio'"
        ),
        execute
    )
    .unwrap();
    assert_eq!(status(cancel(&app, id, failed)).await, 404);
    assert_eq!(render_id(&db, id).await, Some(failed));
    let edit = form(&EDIT[..3])
        .text("volume", "100")
        .text("replace", "false");
    assert_eq!(status(render(&app, id, revision, edit)).await, 202);
    let retry = render_id(&db, id).await.unwrap();
    assert_ne!(retry, failed);
    assert_eq!(status(cancel(&app, id, failed)).await, 404);
    let saved: (String, i32, Option<String>, i32, bool) = machines_sql!(
        &db.pool,
        sqlx::query_as(
            "select state, progress, error, volume, replace_original from timelapse_renders where id = $1",
        )
        .bind(retry),
        fetch_one
    )
    .unwrap();
    assert_eq!(saved, ("queued".into(), 0, None, 100, false));
}

#[tokio::test]
async fn cancellation_requires_json_and_a_valid_task_id() {
    let (db, app) = common::serve_with_database().await;
    let (id, revision) = clip(&db).await;
    assert_eq!(status(render(&app, id, revision, form(&EDIT))).await, 202);
    let queued = render_id(&db, id).await.unwrap();
    let url = format!("{}/api/printers/timelapses/{id}/cancel", app.url);
    let post = || common::client().post(&url);
    let plain = json!({ "render_id": queued }).to_string();
    assert_eq!(
        status(post().header("content-type", "text/plain").body(plain)).await,
        415
    );
    for body in [json!({}), json!({"render_id": "private"})] {
        let response = post().json(&body).send().await.unwrap();
        assert_eq!(response.status(), 422);
        assert!(response.bytes().await.unwrap().is_empty());
    }
    assert_eq!(render_id(&db, id).await, Some(queued));
}

#[tokio::test]
async fn guests_and_members_cannot_queue_or_cancel_renders() {
    let (db, app) = common::serve_with_database().await;
    let (id, revision) = clip(&db).await;
    let (other, other_revision) = clip(&db).await;
    assert_eq!(status(render(&app, id, revision, form(&EDIT))).await, 202);
    let queued = render_id(&db, id).await.unwrap();
    let member = common::session_cookie(&db.host_pool, common::test_provider().id).await;
    for (cookie, expected) in [("unrelated=guest", 401), (member.as_str(), 403)] {
        let edit = render(&app, other, other_revision, form(&EDIT));
        for request in [edit, cancel(&app, id, queued)] {
            assert_eq!(status(request.header("Cookie", cookie)).await, expected);
        }
    }
    assert_eq!(render_id(&db, id).await, Some(queued));
    assert_eq!(render_id(&db, other).await, None);
}
