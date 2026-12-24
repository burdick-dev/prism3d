//! Camera preferences are private profile settings, independent of the saved fleet view.

mod common;

use common::add_profile;
use common::profile_cookie;
use common::read_profile_preference;
use reqwest::StatusCode;
use reqwest::header;
use serde_json::Value;
use serde_json::json;
use uuid::Uuid;

const CAMERAS: &str = "/api/printers/camera-preferences";
const DISPLAY: &str = "/api/printers/display-preference";

async fn serve(db: &common::Database, provider: prism3d::Provider) -> String {
    common::serve_with(
        db,
        common::Options {
            providers: vec![provider],
            ..common::Options::default()
        },
    )
    .await
    .url
}

fn defaults(profile: Uuid) -> Value {
    json!({
        "live_feeds": "all",
        "max_live_feeds": 2,
        "snapshot_interval_seconds": 10,
        "show_without_camera": true,
        "profile_scope": profile,
    })
}

async fn save(url: &str, cookie: &str, preference: &Value) -> StatusCode {
    common::client()
        .put(url)
        .header(header::COOKIE, cookie)
        .json(preference)
        .send()
        .await
        .expect("send fleet preference PUT")
        .status()
}

#[tokio::test]
async fn camera_settings_persist_for_one_profile_without_changing_its_default_view() {
    let db = common::database().await;
    let provider = common::test_provider();
    let ada = add_profile(&db.host_pool, "Ada").await;
    let grace = add_profile(&db.host_pool, "Grace").await;
    let ada_cookie = profile_cookie(&db.host_pool, provider.id, ada).await;
    let grace_cookie = profile_cookie(&db.host_pool, provider.id, grace).await;
    let base = serve(&db, provider.clone()).await;
    let view = json!({ "default_view": "compact", "profile_scope": ada });
    assert_eq!(
        save(&format!("{base}{DISPLAY}"), &ada_cookie, &view).await,
        StatusCode::NO_CONTENT
    );

    let url = format!("{base}{CAMERAS}");
    assert_eq!(
        read_profile_preference(&url, &ada_cookie).await,
        defaults(ada)
    );
    let mut saved = json!({
        "live_feeds": "limited",
        "max_live_feeds": 16,
        "snapshot_interval_seconds": 120,
        "show_without_camera": false,
        "max_fps": 5,
        "profile_scope": ada,
    });
    assert_eq!(
        save(&url, &ada_cookie, &saved).await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(read_profile_preference(&url, &ada_cookie).await, saved);
    saved["live_feeds"] = json!("paused");
    saved["max_live_feeds"] = json!(1);
    saved["snapshot_interval_seconds"] = json!(5);
    assert_eq!(
        save(&url, &ada_cookie, &saved).await,
        StatusCode::NO_CONTENT
    );

    let restarted = serve(&db, provider).await;
    let url = format!("{restarted}{CAMERAS}");
    assert_eq!(read_profile_preference(&url, &ada_cookie).await, saved);
    assert_eq!(
        read_profile_preference(&url, &grace_cookie).await,
        defaults(grace)
    );
    assert_eq!(
        read_profile_preference(&format!("{restarted}{DISPLAY}"), &ada_cookie).await,
        view
    );
}

#[tokio::test]
async fn older_clients_preserve_the_frame_rate_limit_and_only_zero_clears_it() {
    let db = common::database().await;
    let provider = common::test_provider();
    let profile = add_profile(&db.host_pool, "Ada").await;
    let cookie = profile_cookie(&db.host_pool, provider.id, profile).await;
    let url = format!("{}{CAMERAS}", serve(&db, provider).await);

    let mut legacy = defaults(profile);
    assert_eq!(save(&url, &cookie, &legacy).await, StatusCode::NO_CONTENT);
    assert_eq!(read_profile_preference(&url, &cookie).await, legacy);

    let mut limited = legacy.clone();
    for fps in [1, 2, 5, 10, 15] {
        limited["max_fps"] = json!(fps);
        assert_eq!(save(&url, &cookie, &limited).await, StatusCode::NO_CONTENT);
        assert_eq!(read_profile_preference(&url, &cookie).await, limited);
    }

    legacy["live_feeds"] = json!("paused");
    assert_eq!(save(&url, &cookie, &legacy).await, StatusCode::NO_CONTENT);
    limited["live_feeds"] = json!("paused");
    assert_eq!(read_profile_preference(&url, &cookie).await, limited);

    limited["max_fps"] = json!(0);
    assert_eq!(save(&url, &cookie, &limited).await, StatusCode::NO_CONTENT);
    assert_eq!(read_profile_preference(&url, &cookie).await, legacy);
}

#[tokio::test]
async fn a_stale_camera_save_leaves_both_profiles_unchanged() {
    let db = common::database().await;
    let provider = common::test_provider();
    let ada = add_profile(&db.host_pool, "Ada").await;
    let grace = add_profile(&db.host_pool, "Grace").await;
    let ada_cookie = profile_cookie(&db.host_pool, provider.id, ada).await;
    let grace_cookie = profile_cookie(&db.host_pool, provider.id, grace).await;
    let url = format!("{}{CAMERAS}", serve(&db, provider).await);

    let mut stale = read_profile_preference(&url, &ada_cookie).await;
    stale["live_feeds"] = json!("paused");
    stale["max_fps"] = json!(10);
    assert_eq!(
        save(&url, &grace_cookie, &stale).await,
        StatusCode::PRECONDITION_FAILED
    );
    assert_eq!(
        read_profile_preference(&url, &ada_cookie).await,
        defaults(ada)
    );
    assert_eq!(
        read_profile_preference(&url, &grace_cookie).await,
        defaults(grace)
    );
}

#[tokio::test]
async fn camera_preferences_require_a_current_session_even_in_an_open_workshop() {
    let db = common::database().await;
    let provider = common::test_provider();
    let removed = add_profile(&db.host_pool, "Ada").await;
    let old_cookie = profile_cookie(&db.host_pool, provider.id, removed).await;
    let url = format!("{}{CAMERAS}", serve(&db, provider).await);
    sqlx::query("delete from profiles where id = $1")
        .bind(removed)
        .execute(&db.host_pool)
        .await
        .expect("remove the profile before its next request");

    let client = common::client();
    for cookie in ["", &old_cookie] {
        let read = client
            .get(&url)
            .header(header::COOKIE, cookie)
            .send()
            .await
            .expect("read camera preferences without a current session");
        assert_eq!(read.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(
            save(&url, cookie, &defaults(removed)).await,
            StatusCode::UNAUTHORIZED
        );
    }
    let no_body = client
        .put(&url)
        .send()
        .await
        .expect("send a camera preferences PUT without a session or body");
    assert_eq!(no_body.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn a_camera_save_that_writes_no_preference_is_not_acknowledged() {
    let db = common::database().await;
    let provider = common::test_provider();
    let profile = add_profile(&db.host_pool, "Ada").await;
    let cookie = profile_cookie(&db.host_pool, provider.id, profile).await;
    let url = format!("{}{CAMERAS}", serve(&db, provider).await);
    let mut preference = read_profile_preference(&url, &cookie).await;
    preference["live_feeds"] = json!("paused");

    // A suppressed upsert reports zero rows affected even though Host admits the profile.
    sqlx::raw_sql(
        "create function skip_camera_save() returns trigger language plpgsql as $$
         begin
             return null;
         end;
         $$;
         create trigger skip_camera_save before insert on machine_profile_preferences
             for each row execute function skip_camera_save();",
    )
    .execute(&db.pool)
    .await
    .expect("suppress camera preference inserts in the test database");

    assert_eq!(
        save(&url, &cookie, &preference).await,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        read_profile_preference(&url, &cookie).await,
        defaults(profile)
    );
}

#[tokio::test]
async fn invalid_camera_settings_are_rejected_without_a_partial_save() {
    let db = common::database().await;
    let provider = common::test_provider();
    let profile = add_profile(&db.host_pool, "Ada").await;
    let cookie = profile_cookie(&db.host_pool, provider.id, profile).await;
    let url = format!("{}{CAMERAS}", serve(&db, provider).await);
    let mut initial = defaults(profile);
    initial["max_fps"] = json!(5);
    assert_eq!(save(&url, &cookie, &initial).await, StatusCode::NO_CONTENT);
    for (key, value) in [
        ("live_feeds", json!("always")),
        ("max_live_feeds", json!(0)),
        ("max_live_feeds", json!(17)),
        ("max_live_feeds", json!(2.5)),
        ("snapshot_interval_seconds", json!(20)),
        ("show_without_camera", json!("true")),
        ("max_fps", json!(-1)),
        ("max_fps", json!(3)),
        ("max_fps", json!(16)),
        ("max_fps", json!(257)),
        ("max_fps", json!(2.5)),
        ("max_fps", json!("5")),
        ("max_fps", json!(null)),
        ("profile_scope", json!("not a UUID")),
    ] {
        let mut invalid = initial.clone();
        invalid["show_without_camera"] = json!(false);
        invalid[key] = value;
        assert_eq!(
            save(&url, &cookie, &invalid).await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{invalid}"
        );
        assert_eq!(read_profile_preference(&url, &cookie).await, initial);
    }
    let mut incomplete = initial.clone();
    incomplete
        .as_object_mut()
        .expect("camera preferences are a JSON object")
        .remove("profile_scope");
    assert_eq!(
        save(&url, &cookie, &incomplete).await,
        StatusCode::UNPROCESSABLE_ENTITY
    );
}

#[tokio::test]
async fn postgres_rejects_invalid_camera_settings_and_fleet_view() {
    let db = common::database().await;
    // One database round trip; each exception block rolls back independently so another
    // constraint cannot mask the field under test.
    sqlx::query(
        "do $$
         declare
             profile uuid;
         begin
             insert into machine_profile_preferences (profile_id) values (gen_random_uuid())
                 returning profile_id into profile;
             begin
                 update machine_profile_preferences set fleet_default_view = 'list' where profile_id = profile;
                 raise exception 'Postgres accepted an unknown default layout';
             exception when check_violation then null;
             end;
             begin
                 update machine_profile_preferences set camera_live_feeds = 'always' where profile_id = profile;
                 raise exception 'Postgres accepted an unknown playback mode';
             exception when check_violation then null;
             end;
             begin
                 update machine_profile_preferences set camera_max_live_feeds = 0 where profile_id = profile;
                 raise exception 'Postgres accepted a limit below one';
             exception when check_violation then null;
             end;
             begin
                 update machine_profile_preferences set camera_max_live_feeds = 17 where profile_id = profile;
                 raise exception 'Postgres accepted a limit above sixteen';
             exception when check_violation then null;
             end;
             begin
                 update machine_profile_preferences set camera_snapshot_interval_seconds = 20
                     where profile_id = profile;
                 raise exception 'Postgres accepted an unsupported snapshot interval';
             exception when check_violation then null;
             end;
             begin
                 update machine_profile_preferences set camera_max_fps = 3 where profile_id = profile;
                 raise exception 'Postgres accepted an unsupported frame rate limit';
             exception when check_violation then null;
             end;
         end;
         $$",
    )
    .execute(&db.pool)
    .await
    .expect("Postgres rejects each invalid preference with a CHECK violation");
}
