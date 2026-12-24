//! A loopback Moonraker job with a separate still endpoint. Recording is
//! opt-in; the gallery and worker share the migrated Machines database.
use super::*;
use crate::machines_sql;
use axum::{Json, Router, extract::RawQuery, routing::get};
use std::sync::Mutex;

const BASE: &str = "/api/printers/timelapses";
const WAIT: Duration = Duration::from_secs(15);

/// A stored job and clip for tests that do not need to capture live frames.
pub(super) struct StoredClip<'a> {
    pub(super) printer: Uuid,
    pub(super) printer_name: &'a str,
    pub(super) name: &'a str,
    pub(super) state: &'a str,
    pub(super) job_ended: bool,
    pub(super) video: Option<&'a [u8]>,
    pub(super) duration: Option<f64>,
}

impl StoredClip<'_> {
    pub(super) async fn insert(&self, db: &common::Database) -> (Uuid, Uuid) {
        let job = Uuid::new_v4();
        let id = Uuid::new_v4();
        let revision = Uuid::new_v4();
        // A clip can outlive its printer. Keep the job association only for a saved printer.
        machines_sql!(&db.pool, |pool, timestamp| {
            let at = chrono::DateTime::UNIX_EPOCH;
            let mut tx = pool.begin().await.unwrap();
            sqlx::query(
                "insert into jobs (id, printer_id, printer_name, created_at, started_at, ended_at)
                 values ($1, (select id from printers where id = $2), $3, $4, $4, $5)",
            )
            .bind(job)
            .bind(self.printer)
            .bind(self.printer_name)
            .bind(timestamp(at))
            .bind(self.job_ended.then(|| timestamp(at)))
            .execute(&mut *tx)
            .await
            .unwrap();
            sqlx::query(
                "insert into timelapses
                     (id, revision, job_id, printer_id, printer_name, name, kind, state, video, duration)
                 values ($1, $2, $3, $4, $5, $6, 'layers', $7, $8, $9)",
            )
            .bind(id)
            .bind(revision)
            .bind(job)
            .bind(self.printer)
            .bind(self.printer_name)
            .bind(self.name)
            .bind(self.state)
            .bind(self.video)
            .bind(self.duration)
            .execute(&mut *tx)
            .await
            .unwrap();
            tx.commit().await.unwrap();
        });
        (id, revision)
    }
}

struct Print {
    report: (&'static str, u32),
    pause_after_job_query: bool,
}

impl Print {
    fn query(&mut self, query: Option<&str>) -> (&'static str, u32) {
        let snapshot = self.report;
        if query == Some("print_stats&virtual_sdcard") && self.pause_after_job_query {
            // Return printing/layer 1 to the job query, but pause on layer 2
            // before this poll can request readings.
            self.report = ("paused", 2);
            self.pause_after_job_query = false;
        }
        snapshot
    }
}

async fn printer(status: Arc<Mutex<Print>>) -> String {
    let router = Router::new()
        .route(
            "/server/info",
            get(|| async { Json(json!({"result":{"klippy_state":"ready","components":[]}})) }),
        )
        .route(
            "/printer/objects/list",
            get(|| async { Json(json!({"result":{"objects":["print_stats","extruder"]}})) }),
        )
        .route(
            "/printer/objects/query",
            get(move |RawQuery(query): RawQuery| async move {
                let (state, layer) = status.lock().unwrap().query(query.as_deref());
                Json(json!({"result":{"status":{
                    "print_stats":{"state":state,"filename":"jobs/gear.gcode","filament_used":1.0,
                        "info":{"current_layer":layer,"total_layer":400}},
                    "virtual_sdcard":{"progress":0.1},"extruder":{"temperature":200}
                }}}))
            }),
        );
    common::serve_fake(router).await
}

async fn setup(db: &common::Database) -> (App, Uuid, Arc<Mutex<Print>>) {
    let print = Arc::new(Mutex::new(Print {
        report: ("standby", 0),
        pause_after_job_query: false,
    }));
    let address = printer(print.clone()).await;
    let mut jpeg = Vec::new();
    jpeg_encoder::Encoder::new(&mut jpeg, 90)
        .encode(&[145; 32 * 24 * 3], 32, 24, jpeg_encoder::ColorType::Rgb)
        .unwrap();
    let camera = common::serve_fake(Router::new().route(
        "/still",
        get(move || async move { ([("content-type", "image/jpeg")], jpeg) }),
    ))
    .await
    .parse::<std::net::SocketAddr>()
    .unwrap();
    let app = common::serve_with(
        db,
        common::Options {
            sessions: prism3d::Sessions::new(Duration::from_millis(50)),
            cameras: prism3d::Cameras::with_fixture(Duration::from_secs(2), camera),
            ..Default::default()
        },
    )
    .await;
    let created=common::client().post(format!("{}/api/printers",app.url))
        .json(&json!({"name":"Bench","model":"snapmaker-u1","address":address,
            "camera":format!("http://camera.invalid:{}/never",camera.port()),
            "snapshot_url":format!("http://camera.invalid:{}/still",camera.port()),"camera_rotation":90}))
        .send().await.unwrap();
    assert_eq!(created.status(), 201);
    let id = listed(&app).await["id"].as_str().unwrap().parse().unwrap();
    (app, id, print)
}

async fn set(app: &App, id: Uuid, mode: &str) {
    let previous = if mode == "layers" { "off" } else { "layers" };
    let response = common::client()
        .put(format!("{}{BASE}/settings", app.url))
        .json(&json!({"printers":[{"id":id,"mode":mode,"expected":previous}]}))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 204);
}

async fn until(db: &common::Database, predicate: &'static str) {
    let sql = format!("select exists (select 1 from {predicate})");
    wait_for(db, &sql).await;
}

async fn wait_for(db: &common::Database, sql: &str) {
    within(WAIT, async {
        // The caller supplies only static fixture predicates, never external input.
        while !machines_sql!(
            &db.pool,
            sqlx::query_scalar::<_, bool>(sqlx::AssertSqlSafe(sql)),
            fetch_one
        )
        .unwrap()
        {
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await;
}

#[tokio::test]
async fn settings_apply_only_to_new_jobs_and_layer_numbers_are_not_replayed() {
    let db = common::database().await;
    let (app, id, print) = setup(&db).await;
    print.lock().unwrap().report = ("printing", 1);
    until(&db, "jobs where ended_at is null").await;
    set(&app, id, "layers").await;
    print.lock().unwrap().report = ("printing", 2);
    until(&db, "printers where cast(details->>'layer' as text)='2'").await;
    print.lock().unwrap().report = ("complete", 2);
    until(&db, "jobs where ended_at is not null").await;
    assert_eq!(
        machines_sql!(
            &db.pool,
            sqlx::query_scalar::<_, i64>("select count(*) from timelapses"),
            fetch_one
        )
        .unwrap(),
        0
    );
    print.lock().unwrap().report = ("standby", 0);
    until(&db, "printers where job_state='standby'").await;
    print.lock().unwrap().report = ("printing", 1);
    until(&db, "timelapse_frames where layer=1").await;
    set(&app, id, "off").await;
    print.lock().unwrap().pause_after_job_query = true;
    until(&db, "printers where job_state='paused'").await;
    print.lock().unwrap().report = ("printing", 3);
    until(&db, "timelapse_frames where layer=3").await;
    print.lock().unwrap().report = ("printing", 2);
    until(&db, "printers where cast(details->>'layer' as text)='2'").await;
    print.lock().unwrap().report = ("complete", 4);
    until(
        &db,
        "timelapses t join jobs j on t.job_id=j.id where j.ended_at is not null",
    )
    .await;
    let layers: Vec<i32> = machines_sql!(
        &db.pool,
        sqlx::query_scalar("select layer from timelapse_frames order by layer"),
        fetch_all
    )
    .unwrap();
    assert_eq!(layers, [1, 3]);
    let (name, rotation): (String, i16) = machines_sql!(
        &db.pool,
        sqlx::query_as("select name,rotation from timelapses"),
        fetch_one
    )
    .unwrap();
    assert_eq!((name.as_str(), rotation), ("gear.gcode", 90));
}

async fn captured(db: &common::Database, layer: u32) {
    while !machines_sql!(
        &db.pool,
        sqlx::query_scalar::<_, bool>(
            "select exists(select 1 from timelapse_frames where layer=$1)"
        )
        .bind(i32::try_from(layer).unwrap()),
        fetch_one
    )
    .unwrap()
    {
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

#[tokio::test]
async fn a_missing_camera_is_reported_and_never_makes_an_empty_movie() {
    let db = common::database().await;
    let (app, id, print) = setup(&db).await;
    let mut saved = listed(&app).await;
    let change = json!({"name":"Bench","model":"snapmaker-u1","address":saved["address"].take(),"camera_source":"disabled"});
    assert_eq!(edit(&app, id, change).await.status(), 204);
    set(&app, id, "layers").await;
    print.lock().unwrap().report = ("printing", 0);
    until(&db, "timelapses where state='capturing'").await;
    print.lock().unwrap().report = ("printing", 1);
    until(&db, "timelapses where incomplete").await;
    print.lock().unwrap().report = ("complete", 2);
    until(&db, "jobs where ended_at is not null").await;
    let task = tokio::spawn(prism3d::run_timelapses(
        db.pool.clone(),
        app.state.printer.sessions().clone(),
    ));
    until(
        &db,
        "timelapses where state='failed' and video is null and layers is null",
    )
    .await;
    machines_sql!(&db.pool, |pool| pool.close().await);
    within(WAIT, task).await.unwrap();
}

#[tokio::test]
async fn a_capture_limit_is_visible_instead_of_silently_truncating_the_recording() {
    let db = common::database().await;
    let (app, id, print) = setup(&db).await;
    set(&app, id, "layers").await;
    print.lock().unwrap().report = ("printing", 1);
    within(WAIT, captured(&db, 1)).await;
    machines_sql!(
        &db.pool,
        sqlx::query("update timelapses set frame_bytes=536870912"),
        execute
    )
    .unwrap();
    print.lock().unwrap().report = ("printing", 2);
    until(&db, "timelapses where incomplete and layers=1").await;
    let library: Value = reqwest::get(format!("{}{BASE}", app.url))
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(library["clips"][0]["incomplete"], true);
    assert_eq!(library["clips"][0]["layers"], 1);
}

#[tokio::test]
async fn canceling_an_active_render_keeps_the_source_bytes_and_revision() {
    let Some(movie) = cancellation_movie() else {
        return;
    };
    let (db, app) = common::serve_with_database().await;
    let original = StoredClip {
        printer: Uuid::new_v4(),
        printer_name: "Studio",
        name: "Vase",
        state: "ready",
        job_ended: false,
        video: Some(&movie),
        duration: Some(10.0),
    };
    let (id, revision) = original.insert(&db).await;
    let render = Uuid::new_v4();
    machines_sql!(
        &db.pool,
        sqlx::query(
            "insert into timelapse_renders(id,clip_id,state,end_seconds,speed,replace_original)
             values($1,$2,'queued',10,0.5,true)",
        )
        .bind(render)
        .bind(id),
        execute
    )
    .unwrap();
    let task = tokio::spawn(prism3d::run_timelapses(
        db.pool.clone(),
        app.state.printer.sessions().clone(),
    ));
    until(
        &db,
        "timelapse_renders where state='running' and progress>0",
    )
    .await;
    let response = common::client()
        .post(format!("{}{BASE}/{id}/cancel", app.url))
        .json(&json!({"render_id":render}))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 204);
    // Let another queued job settle, proving the worker released the canceled one.
    StoredClip {
        printer: Uuid::new_v4(),
        name: "Other",
        state: "processing",
        video: None,
        duration: None,
        ..original
    }
    .insert(&db)
    .await;
    until(&db, "timelapses where state='failed' and name='Other'").await;
    let (saved, bytes): (Uuid, Vec<u8>) = machines_sql!(
        &db.pool,
        sqlx::query_as("select revision,video from timelapses where id=$1").bind(id),
        fetch_one
    )
    .unwrap();
    assert_eq!(saved, revision);
    assert_eq!(bytes, movie);
    task.abort();
}

fn cancellation_movie() -> Option<Vec<u8>> {
    let movie = std::process::Command::new("ffmpeg")
        .args([
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "color=blue:size=1280x720:rate=24",
            "-frames:v",
            "240",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-movflags",
            "frag_keyframe+empty_moov",
            "-f",
            "mp4",
            "pipe:1",
        ])
        .output()
        .ok()?;
    assert!(movie.status.success());
    Some(movie.stdout)
}

#[tokio::test]
async fn background_worker_renders_the_saved_frames_and_preserves_the_original_on_copy() {
    if std::process::Command::new("ffmpeg")
        .arg("-version")
        .output()
        .is_err()
    {
        eprintln!("requires FFmpeg; also exercised by the Compose camera-test scenario");
        return;
    }
    let db = common::database().await;
    let (app, id, print) = setup(&db).await;
    set(&app, id, "layers").await;
    for layer in 1..=6 {
        print.lock().unwrap().report = ("printing", layer);
        within(WAIT, captured(&db, layer)).await;
    }
    print.lock().unwrap().report = ("complete", 6);
    until(&db, "jobs where ended_at is not null").await;
    // Start after the last poll, as on a server restart.
    let task = tokio::spawn(prism3d::run_timelapses(
        db.pool.clone(),
        app.state.printer.sessions().clone(),
    ));
    until(&db, "timelapses where state='ready'").await;
    let (clip, bytes): (Uuid, Vec<u8>) = machines_sql!(
        &db.pool,
        sqlx::query_as("select id,video from timelapses"),
        fetch_one
    )
    .unwrap();
    assert_eq!(&bytes[4..8], b"ftyp");
    assert_eq!(
        machines_sql!(
            &db.pool,
            sqlx::query_scalar::<_, i64>("select count(*) from timelapse_frames"),
            fetch_one
        )
        .unwrap(),
        0
    );
    submit(&app, clip, false).await;
    until(&db, "timelapses where kind='edited' and state='ready'").await;
    let original = saved_video(&db, clip).await;
    assert_eq!(original, bytes);
    submit(&app, clip, true).await;
    wait_for(&db, "select count(*)=2 from timelapses where kind='edited'").await;
    let updated = saved_video(&db, clip).await;
    assert_ne!(updated, bytes);
    task.abort();
}

async fn saved_video(db: &common::Database, clip: Uuid) -> Vec<u8> {
    machines_sql!(
        &db.pool,
        sqlx::query_scalar("select video from timelapses where id=$1").bind(clip),
        fetch_one
    )
    .unwrap()
}

async fn submit(app: &App, id: Uuid, replace: bool) {
    let revision = machines_sql!(
        &app.state.pool,
        sqlx::query_scalar::<_, Uuid>("select revision from timelapses where id=$1").bind(id),
        fetch_one
    )
    .unwrap();
    let form = reqwest::multipart::Form::new()
        .text("start", "0")
        .text("end", "0.20")
        .text("speed", "0.5")
        .text("volume", "75")
        .text("replace", replace.to_string());
    let result = common::client()
        .post(format!("{}{BASE}/{id}/render", app.url))
        .header("X-Prism3D-Timelapse", "1")
        .header("X-Prism3D-Timelapse-Revision", revision.to_string())
        .multipart(form)
        .send()
        .await
        .unwrap();
    assert_eq!(result.status(), 202);
}

#[tokio::test]
async fn a_review_binds_only_the_selected_file_and_never_follows_a_replaced_printer() {
    let db = common::database().await;
    let (app, printer) = bambu_printer(&db, "bambu-x1c", 9).await;
    let id = Uuid::new_v4();
    let choice = Uuid::new_v4();
    machines_sql!(
        &db.pool,
        |timestamp| sqlx::query(
            "insert into jobs(id,printer_id,observed_binding,created_at,started_at,ended_at)
             values($1,$2,$3,$4,$4,$4)"
        )
        .bind(id)
        .bind(printer)
        .bind(Uuid::new_v4())
        .bind(timestamp(chrono::DateTime::UNIX_EPOCH)),
        execute
    )
    .unwrap();
    machines_sql!(
        &db.pool,
        sqlx::query(
            "insert into timelapses (id,job_id,printer_id,printer_name,name,kind,state,choices,revision)
             values ($1,$1,$2,'Atlas','Gear','bambu','review',$3,$4)",
        )
        .bind(id)
        .bind(printer)
        .bind(json!([{"id":choice,"name":"gear.avi","size":400,"modified":null}]))
        .bind(Uuid::new_v4()),
        execute
    )
    .unwrap();
    let post = |suffix: &str| common::client().post(format!("{}{BASE}/{id}/{suffix}", app.url));
    let attach = |which: Uuid| post("attach").json(&json!({"choice_id":which}));
    assert_eq!(attach(Uuid::new_v4()).send().await.unwrap().status(), 409);
    assert_eq!(attach(choice).send().await.unwrap().status(), 202);
    assert_eq!(attach(choice).send().await.unwrap().status(), 409);
    assert_eq!(
        post("retry")
            .json(&json!({}))
            .send()
            .await
            .unwrap()
            .status(),
        409
    );
    let task = tokio::spawn(prism3d::run_timelapses(
        db.pool.clone(),
        app.state.printer.sessions().clone(),
    ));
    until(
        &db,
        "timelapses where state='failed' and error='The printer connection changed.'",
    )
    .await;
    task.abort();
    assert_eq!(
        post("retry")
            .json(&json!({}))
            .send()
            .await
            .unwrap()
            .status(),
        202
    );
}
