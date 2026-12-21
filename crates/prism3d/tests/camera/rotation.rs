use super::{anonymous, common, edit, json, listed, workshop};

#[tokio::test]
async fn rotating_a_camera_keeps_both_the_stream_and_the_separate_still() {
    let db = common::database().await;
    let (app, id) = workshop(&db, "rtsp://live.test/feed").await;
    let still = json!({"snapshot_url": "http://still.test/photo.jpg"});
    assert_eq!(edit(&app, id, still).await.status(), 204);
    let before = listed(&app).await;
    assert!(before.get("camera_rotation").is_none());
    assert!(before["camera"]["revision"].is_string());
    assert!(before["camera"]["still_revision"].is_string());

    for degrees in [90, 180, 270, 0] {
        let change = json!({"camera_rotation": degrees});
        assert_eq!(edit(&app, id, change).await.status(), 204);
        let rotated = listed(&app).await;
        assert_eq!(rotated["camera_rotation"], degrees);
        assert_eq!(rotated["camera"], before["camera"]);
        assert_eq!(rotated["camera_config"], before["camera_config"]);
    }

    let guest = anonymous::serve(&db.pool).await;
    let shared = listed(&guest).await;
    assert_eq!(shared["camera_rotation"], 0);
    assert!(shared.get("camera_config").is_none());
    let reset = json!({"camera_rotation": null});
    assert_eq!(edit(&app, id, reset).await.status(), 204);
    let restored = listed(&guest).await;
    assert!(restored.get("camera_rotation").is_none());
    assert_eq!(restored["camera"], shared["camera"]);
}

#[tokio::test]
async fn invalid_rotation_refuses_the_entire_edit() {
    let db = common::database().await;
    let (app, id) = workshop(&db, "http://live.test/stream").await;
    let saved = json!({"camera_rotation": 180});
    assert_eq!(edit(&app, id, saved).await.status(), 204);
    for invalid in [json!(-90), json!(45), json!(360), json!("90"), json!(90.5)] {
        let change = json!({"camera_rotation": invalid, "forget_camera": true});
        assert_eq!(edit(&app, id, change).await.status(), 422, "{invalid}");
    }
    let printer = listed(&app).await;
    assert_eq!(printer["camera_rotation"], 180);
    assert_eq!(printer["camera"]["kind"], "mjpeg");
}
