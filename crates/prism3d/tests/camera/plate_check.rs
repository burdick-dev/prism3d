//! Real JPEG captures, calibration storage and comparison through the workshop API.
use super::plate_scene::{area, picture};
use super::*;
use crate::machines_sql;

async fn fixture(db: &common::Database) -> (App, Uuid, Arc<AtomicUsize>) {
    let scene = Arc::new(AtomicUsize::new(0));
    let selected = scene.clone();
    let router = axum::Router::new().route(
        "/plate.jpg",
        axum::routing::get(move || async move {
            (
                [("content-type", "image/jpeg")],
                picture(selected.load(Ordering::SeqCst)),
            )
        }),
    );
    let camera = common::serve_fake(router).await;
    let (app, id) = workshop(db, &format!("http://{camera}/plate.jpg")).await;
    (app, id, scene)
}

fn url(app: &App, id: Uuid) -> String {
    format!("{}/api/printers/{id}/plate-check", app.url)
}

async fn get(endpoint: &str) -> Value {
    let response = common::client().get(endpoint).send().await.unwrap();
    assert_eq!(response.status(), 200);
    assert_eq!(response.headers()["cache-control"], "private, no-store");
    response.json().await.unwrap()
}

async fn post(endpoint: &str, settings: &Value, mut action: Value, expected: u16) -> Value {
    action["revision"] = settings["revision"].clone();
    let response = common::client()
        .post(endpoint)
        .json(&action)
        .send()
        .await
        .unwrap();
    let status = response.status();
    let text = response.text().await.unwrap();
    assert_eq!(
        status,
        expected,
        "{}",
        text.chars().take(100).collect::<String>()
    );
    serde_json::from_str(&text).unwrap_or_default()
}

fn add(photo: &Value) -> Value {
    json!({"action":"add","token":photo["token"],"name":"Daylight","confirmed":true,"area":area()})
}

#[tokio::test]
async fn automatic_checks_require_an_admin_and_saved_calibration_and_reset_on_removal() {
    let db = common::database().await;
    let (app, id, _) = fixture(&db).await;
    let endpoint = url(&app, id);
    let initial = get(&endpoint).await;
    assert_eq!(initial["trigger"], "review");
    assert_eq!(initial["pre_print_enabled"], false);
    let enable = json!({"action":"automatic","enabled":true});
    post(&endpoint, &initial, enable.clone(), 422).await;
    let photo = post(&endpoint, &initial, json!({"action":"preview"}), 200).await;
    let calibrated = post(&endpoint, &initial, add(&photo), 200).await;
    let enabled = post(&endpoint, &calibrated, enable.clone(), 200).await;
    assert_eq!(enabled["pre_print_enabled"], true);
    assert_eq!(get(&endpoint).await, enabled);
    let off = json!({"action":"automatic","enabled":false});
    post(&endpoint, &calibrated, off.clone(), 409).await;
    let disabled = post(&endpoint, &enabled, off, 200).await;
    assert_eq!(disabled["pre_print_enabled"], false);
    let enabled = post(&endpoint, &disabled, enable.clone(), 200).await;
    let removed = post(
        &endpoint,
        &enabled,
        json!({"action":"remove","id":enabled["references"][0]["id"]}),
        200,
    )
    .await;
    assert_eq!(removed["pre_print_enabled"], false);
    post(&endpoint, &removed, enable.clone(), 422).await;
    let photo = post(&endpoint, &removed, json!({"action":"preview"}), 200).await;
    let calibrated = post(&endpoint, &removed, add(&photo), 200).await;
    post(&endpoint, &calibrated, enable, 200).await;
    assert_eq!(
        edit(&app, id, json!({"camera_rotation":90})).await.status(),
        204
    );
    assert_eq!(get(&endpoint).await["pre_print_enabled"], false);
}

#[tokio::test]
async fn a_check_compares_a_new_frame_to_the_exact_preview_and_never_clears_the_plate() {
    let db = common::database().await;
    let (app, id, scene) = fixture(&db).await;
    let endpoint = url(&app, id);
    machines_sql!(
        &db.pool,
        sqlx::query("update printers set job_state='complete',plate_cleared=false where id=$1")
            .bind(id),
        execute
    )
    .unwrap();
    let bed: Uuid = machines_sql!(
        &db.pool,
        sqlx::query_scalar("select bed_revision from printers where id=$1").bind(id),
        fetch_one
    )
    .unwrap();
    let initial = get(&endpoint).await;
    assert_eq!(initial["references"], json!([]));
    assert!(initial["area"].is_null());
    post(&endpoint, &initial, json!({"action":"check"}), 422).await;
    let photo = post(&endpoint, &initial, json!({"action":"preview"}), 200).await;
    scene.store(1, Ordering::SeqCst);
    let settings = post(&endpoint, &initial, add(&photo), 200).await;
    assert_eq!(get(&endpoint).await, settings);
    assert_eq!(settings["area"], area());
    let reference = &settings["references"][0];
    assert_eq!(reference["name"], "Daylight");
    assert_eq!(reference["image"], photo["image"]);
    for (n, verdict) in [(1, "change"), (0, "match"), (2, "lighting")] {
        scene.store(n, Ordering::SeqCst);
        let result = post(&endpoint, &settings, json!({"action":"check"}), 200).await;
        assert_eq!(result["verdict"], verdict);
        if n == 1 {
            assert_eq!(result["reference_id"], reference["id"]);
            assert!(result["marks"].as_array().unwrap().contains(&json!(8080)));
        }
    }
    let after: (Uuid, bool) = machines_sql!(
        &db.pool,
        sqlx::query_as("select bed_revision,plate_cleared from printers where id=$1").bind(id),
        fetch_one
    )
    .unwrap();
    assert_eq!(after, (bed, false));
    let removed = post(
        &endpoint,
        &settings,
        json!({"action":"remove","id":reference["id"]}),
        200,
    )
    .await;
    assert_eq!(removed["references"], json!([]));
    post(&endpoint, &removed, json!({"action":"check"}), 422).await;
}

#[tokio::test]
async fn a_dark_reference_is_not_saved_as_a_usable_calibration() {
    let db = common::database().await;
    let (app, id, scene) = fixture(&db).await;
    let endpoint = url(&app, id);
    let initial = get(&endpoint).await;
    scene.store(2, Ordering::SeqCst);
    let photo = post(&endpoint, &initial, json!({"action":"preview"}), 200).await;
    let refused = post(&endpoint, &initial, add(&photo), 422).await;
    assert_eq!(refused["error"], "reference_lighting");
    assert_eq!(get(&endpoint).await, initial);
}

#[tokio::test]
async fn only_admins_can_see_or_change_calibration_or_request_photos() {
    let db = common::database().await;
    let (app, id, _) = fixture(&db).await;
    let endpoint = url(&app, id);
    let initial = get(&endpoint).await;
    let member = common::session_cookie(&db.host_pool, common::test_provider().id).await;
    for (cookie, status) in [("other=guest", 401), (member.as_str(), 403)] {
        let client = common::client();
        for request in [
            client.get(&endpoint),
            client
                .post(&endpoint)
                .json(&json!({"action":"automatic","enabled":true,"revision":initial["revision"]})),
            client
                .post(&endpoint)
                .json(&json!({"action":"preview","revision":initial["revision"]})),
            client
                .post(&endpoint)
                .json(&json!({"action":"area","area":area(),"revision":initial["revision"]})),
        ] {
            let response = request.header("Cookie", cookie).send().await.unwrap();
            assert_eq!(response.status(), status);
            assert!(response.bytes().await.unwrap().is_empty());
        }
    }
    let form = common::client()
        .post(&endpoint)
        .body("action=preview")
        .send()
        .await
        .unwrap();
    assert_eq!(form.status(), 415);
    assert_eq!(get(&endpoint).await, initial);
}

#[tokio::test]
async fn calibration_is_bound_to_the_selected_camera_and_preview() {
    let db = common::database().await;
    let (app, id, _) = fixture(&db).await;
    let endpoint = url(&app, id);
    let original = get(&endpoint).await;
    for invalid in [
        json!([[0, 0], [1, 1], [1, 0], [0, 1]]),
        json!([[0, 0], [1, 0], [1, 1], [-1, 1]]),
        json!([[0, 0], [0, 0], [1, 1], [0, 1]]),
    ] {
        post(
            &endpoint,
            &original,
            json!({"action":"area","area":invalid}),
            422,
        )
        .await;
    }
    let save = json!({"action":"area","area":area()});
    let area_saved = post(&endpoint, &original, save.clone(), 200).await;
    assert_eq!(area_saved["area"], area());
    post(&endpoint, &original, save, 409).await;
    let photo = post(&endpoint, &area_saved, json!({"action":"preview"}), 200).await;
    let mut unconfirmed = add(&photo);
    unconfirmed["confirmed"] = json!(false);
    post(&endpoint, &area_saved, unconfirmed, 422).await;
    let saved = post(&endpoint, &area_saved, add(&photo), 200).await;
    post(&endpoint, &saved, add(&photo), 409).await;
    // A control-permission change can restart a session without changing the camera.
    machines_sql!(
        &db.pool,
        sqlx::query("update printers set connection_revision=$2 where id=$1")
            .bind(id)
            .bind(Uuid::new_v4()),
        execute
    )
    .unwrap();
    assert_eq!(get(&endpoint).await, saved);
    assert_eq!(
        edit(&app, id, json!({"camera_rotation":90})).await.status(),
        204
    );
    post(&endpoint, &saved, json!({"action":"check"}), 409).await;
    let rotated = get(&endpoint).await;
    assert!(rotated["area"].is_null());
    assert_eq!(rotated["references"], json!([]));
    let photo = post(&endpoint, &rotated, json!({"action":"preview"}), 200).await;
    let bytes = STANDARD
        .decode(photo["image"].as_str().unwrap().split_once(',').unwrap().1)
        .unwrap();
    let image = image::load_from_memory(&bytes).unwrap();
    assert_eq!((image.width(), image.height()), (200, 320));
    post(&endpoint, &rotated, add(&photo), 200).await;
    assert_eq!(
        edit(&app, id, json!({"forget_camera":true})).await.status(),
        204
    );
    let missing = get(&endpoint).await;
    assert_eq!(missing["references"], json!([]));
    post(&endpoint, &missing, json!({"action":"preview"}), 502).await;
}

#[tokio::test]
async fn reference_limit_is_atomic_and_removal_cannot_cross_printers() {
    let db = common::database().await;
    let (app, id, _) = fixture(&db).await;
    let endpoint = url(&app, id);
    let mut current = get(&endpoint).await;
    for n in 1..=5 {
        let preview = post(&endpoint, &current, json!({"action":"preview"}), 200).await;
        current = post(&endpoint, &current, add(&preview), 200).await;
        assert_eq!(current["references"].as_array().unwrap().len(), n);
    }
    let preview = post(&endpoint, &current, json!({"action":"preview"}), 200).await;
    post(&endpoint, &current, add(&preview), 422).await;
    let other = Uuid::new_v4();
    machines_sql!(
        &db.pool,
        sqlx::query(
            "insert into printers (id, name, address) values ($1,'Second','http://127.0.0.1:8')"
        )
        .bind(other),
        execute
    )
    .unwrap();
    let second = url(&app, other);
    let settings = get(&second).await;
    post(&second, &settings, add(&preview), 409).await;
    post(
        &second,
        &settings,
        json!({"action":"remove","id":current["references"][0]["id"]}),
        404,
    )
    .await;
    assert_eq!(get(&endpoint).await, current);
}

#[tokio::test]
async fn a_camera_edit_while_waiting_for_pixels_discards_the_late_frame() {
    let db = common::database().await;
    let started = Arc::new(tokio::sync::Notify::new());
    let release = Arc::new(tokio::sync::Notify::new());
    let (request, ready) = (started.clone(), release.clone());
    let camera = common::serve_fake(axum::Router::new().route(
        "/plate.jpg",
        axum::routing::get(move || async move {
            request.notify_one();
            ready.notified().await;
            ([("content-type", "image/jpeg")], picture(0))
        }),
    ))
    .await;
    let (app, id) = workshop(&db, &format!("http://{camera}/plate.jpg")).await;
    let endpoint = url(&app, id);
    let settings = get(&endpoint).await;
    let pending = post(&endpoint, &settings, json!({"action":"preview"}), 409);
    let change = async {
        within(Duration::from_secs(5), started.notified()).await;
        assert_eq!(
            edit(&app, id, json!({"camera_rotation":180}))
                .await
                .status(),
            204
        );
        release.notify_one();
    };
    let (response, ()) = tokio::join!(pending, change);
    assert_eq!(response["error"], "calibration_changed");
}
