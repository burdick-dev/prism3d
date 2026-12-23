//! A loopback Moonraker job with a separate still endpoint. Recording is
//! opt-in; the gallery and worker share the migrated workshop database.
use super::*;
use axum::{Json, Router, extract::RawQuery, routing::get};
use std::sync::Mutex;

const BASE: &str = "/api/printers/timelapses";
const WAIT: Duration = Duration::from_secs(15);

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
        &db.pool,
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
    within(WAIT, async {
        let mut sql = sqlx::QueryBuilder::new("select exists (select from ");
        while !sql
            .reset()
            .push(predicate)
            .push(")")
            .build_query_scalar::<bool>()
            .fetch_one(&db.pool)
            .await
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
    until(&db, "printers where details->>'layer'='2'").await;
    print.lock().unwrap().report = ("complete", 2);
    until(&db, "jobs where ended_at is not null").await;
    assert_eq!(
        sqlx::query_scalar::<_, i64>("select count(*) from timelapses")
            .fetch_one(&db.pool)
            .await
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
    until(&db, "printers where details->>'layer'='2'").await;
    print.lock().unwrap().report = ("complete", 4);
    until(
        &db,
        "timelapses t join jobs j on t.job_id=j.id where j.ended_at is not null",
    )
    .await;
    let layers: Vec<i32> = sqlx::query_scalar("select layer from timelapse_frames order by layer")
        .fetch_all(&db.pool)
        .await
        .unwrap();
    assert_eq!(layers, [1, 3]);
    let (name, rotation): (String, i16) = sqlx::query_as("select name,rotation from timelapses")
        .fetch_one(&db.pool)
        .await
        .unwrap();
    assert_eq!((name.as_str(), rotation), ("gear.gcode", 90));
}

async fn captured(db: &common::Database, layer: u32) {
    while !sqlx::query_scalar::<_, bool>(
        "select exists(select from timelapse_frames where layer=$1)",
    )
    .bind(layer as i32)
    .fetch_one(&db.pool)
    .await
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
    db.pool.close().await;
    within(WAIT, task).await.unwrap();
}

#[tokio::test]
async fn a_capture_limit_is_visible_instead_of_silently_truncating_the_recording() {
    let db = common::database().await;
    let (app, id, print) = setup(&db).await;
    set(&app, id, "layers").await;
    print.lock().unwrap().report = ("printing", 1);
    within(WAIT, captured(&db, 1)).await;
    sqlx::query("update timelapses set frame_bytes=536870912")
        .execute(&db.pool)
        .await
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
    let Ok(movie) = std::process::Command::new("ffmpeg")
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
    else {
        return;
    };
    assert!(movie.status.success());
    let (db, app) = common::serve_with_database().await;
    let (id,revision):(Uuid,Uuid)=sqlx::query_as(
        "with job as (insert into jobs(id) values(gen_random_uuid()) returning id)
         insert into timelapses(job_id,printer_id,printer_name,name,kind,state,video,duration)
         select id,gen_random_uuid(),'Studio','Vase','layers','ready',$1,10 from job returning id,revision"
    ).bind(&movie.stdout).fetch_one(&db.pool).await.unwrap();
    let render: Uuid = sqlx::query_scalar(
        "insert into timelapse_renders(clip_id,state,end_seconds,speed,replace_original)
         values($1,'queued',10,0.5,true) returning id",
    )
    .bind(id)
    .fetch_one(&db.pool)
    .await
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
    sqlx::query(
        "with job as (insert into jobs(id) values(gen_random_uuid()) returning id)
         insert into timelapses(job_id,printer_id,printer_name,name,kind,state)
         select id,gen_random_uuid(),'Studio','Other','layers','processing' from job",
    )
    .execute(&db.pool)
    .await
    .unwrap();
    until(&db, "timelapses where state='failed' and name='Other'").await;
    let (saved, bytes): (Uuid, Vec<u8>) =
        sqlx::query_as("select revision,video from timelapses where id=$1")
            .bind(id)
            .fetch_one(&db.pool)
            .await
            .unwrap();
    assert_eq!(saved, revision);
    assert_eq!(bytes, movie.stdout);
    task.abort();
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
    let (clip, bytes): (Uuid, Vec<u8>) = sqlx::query_as("select id,video from timelapses")
        .fetch_one(&db.pool)
        .await
        .unwrap();
    assert_eq!(&bytes[4..8], b"ftyp");
    assert_eq!(
        sqlx::query_scalar::<_, i64>("select count(*) from timelapse_frames")
            .fetch_one(&db.pool)
            .await
            .unwrap(),
        0
    );
    submit(&app, clip, false).await;
    until(&db, "timelapses where kind='edited' and state='ready'").await;
    let original = sqlx::query_scalar::<_, Vec<u8>>("select video from timelapses where id=$1")
        .bind(clip)
        .fetch_one(&db.pool)
        .await
        .unwrap();
    assert_eq!(original, bytes);
    submit(&app, clip, true).await;
    until(&db, "timelapses where kind='edited' having count(*)=2").await;
    let updated = sqlx::query_scalar::<_, Vec<u8>>("select video from timelapses where id=$1")
        .bind(clip)
        .fetch_one(&db.pool)
        .await
        .unwrap();
    assert_ne!(updated, bytes);
    task.abort();
}

async fn submit(app: &App, id: Uuid, replace: bool) {
    let revision = sqlx::query_scalar::<_, Uuid>("select revision from timelapses where id=$1")
        .bind(id)
        .fetch_one(&app.state.pool)
        .await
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
    sqlx::query("insert into jobs(id,printer_id,observed_binding,ended_at) values($1,$2,gen_random_uuid(),now())")
        .bind(id).bind(printer).execute(&db.pool).await.unwrap();
    sqlx::query(
        "insert into timelapses (id,job_id,printer_id,printer_name,name,kind,state,choices)
         values ($1,$1,$2,'Atlas','Gear','bambu','review',$3)",
    )
    .bind(id)
    .bind(printer)
    .bind(json!([{"id":choice,"name":"gear.avi","size":400,"modified":null}]))
    .execute(&db.pool)
    .await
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
