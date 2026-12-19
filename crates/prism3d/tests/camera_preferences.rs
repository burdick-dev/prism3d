//! Camera preferences are private profile settings, independent of the saved fleet view.

mod common;

use std::time::Duration;

use common::add_profile;
use common::profile_cookie;
use common::read_profile_preference;
use reqwest::StatusCode;
use reqwest::header;
use serde_json::Value;
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

const CAMERAS: &str = "/api/printers/camera-preferences";
const DISPLAY: &str = "/api/printers/display-preference";

async fn serve(pool: &PgPool, provider: prism3d::Provider) -> String {
    common::serve_with(
        pool,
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
async fn upgrading_from_0033_keeps_saved_views_and_adds_camera_defaults() {
    let db = test_support::postgres().await;
    let through_display = sqlx::migrate::Migrator::with_migrations(
        sqlx::migrate!()
            .iter()
            .filter(|migration| migration.version <= 33)
            .cloned()
            .collect(),
    );
    through_display
        .run(&db.pool)
        .await
        .expect("migrate through the fleet display preference");
    let cards = add_profile(&db.pool, "Ada").await;
    let compact = add_profile(&db.pool, "Grace").await;
    sqlx::query("update profiles set fleet_default_view = 'compact' where id = $1")
        .bind(compact)
        .execute(&db.pool)
        .await
        .expect("save Compact before the camera preference migration");

    prism3d::migrate(&db.pool)
        .await
        .expect("apply the camera preference migration");
    let new = add_profile(&db.pool, "Katherine").await;
    let provider = common::test_provider();
    let provider_id = provider.id;
    let base = serve(&db.pool, provider).await;
    for (profile, view) in [(cards, "cards"), (compact, "compact"), (new, "cards")] {
        let cookie = profile_cookie(provider_id, profile);
        assert_eq!(
            read_profile_preference(&format!("{base}{DISPLAY}"), &cookie).await,
            json!({ "default_view": view, "profile_scope": profile })
        );
        assert_eq!(
            read_profile_preference(&format!("{base}{CAMERAS}"), &cookie).await,
            defaults(profile)
        );
    }
}

#[tokio::test]
async fn camera_settings_persist_for_one_profile_without_changing_its_default_view() {
    let db = common::database().await;
    let provider = common::test_provider();
    let ada = add_profile(&db.pool, "Ada").await;
    let grace = add_profile(&db.pool, "Grace").await;
    let ada_cookie = profile_cookie(provider.id, ada);
    let grace_cookie = profile_cookie(provider.id, grace);
    let base = serve(&db.pool, provider.clone()).await;
    let view = json!({ "default_view": "compact", "profile_scope": ada });
    assert_eq!(
        save(&format!("{base}{DISPLAY}"), &ada_cookie, &view).await,
        StatusCode::NO_CONTENT
    );

    let url = format!("{base}{CAMERAS}");
    let mut saved = json!({
        "live_feeds": "limited",
        "max_live_feeds": 16,
        "snapshot_interval_seconds": 120,
        "show_without_camera": false,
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

    let restarted = serve(&db.pool, provider).await;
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
async fn a_stale_camera_save_leaves_both_profiles_unchanged() {
    let db = common::database().await;
    let provider = common::test_provider();
    let ada = add_profile(&db.pool, "Ada").await;
    let grace = add_profile(&db.pool, "Grace").await;
    let ada_cookie = profile_cookie(provider.id, ada);
    let grace_cookie = profile_cookie(provider.id, grace);
    let url = format!("{}{CAMERAS}", serve(&db.pool, provider).await);

    let mut stale = read_profile_preference(&url, &ada_cookie).await;
    stale["live_feeds"] = json!("paused");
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
    let removed = add_profile(&db.pool, "Ada").await;
    let old_cookie = profile_cookie(provider.id, removed);
    let url = format!("{}{CAMERAS}", serve(&db.pool, provider).await);
    sqlx::query("delete from profiles where id = $1")
        .bind(removed)
        .execute(&db.pool)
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
async fn a_camera_save_in_flight_is_rejected_when_its_profile_is_removed() {
    let db = common::database().await;
    let provider = common::test_provider();
    let removed = add_profile(&db.pool, "Ada").await;
    let remaining = add_profile(&db.pool, "Grace").await;
    let removed_cookie = profile_cookie(provider.id, removed);
    let remaining_cookie = profile_cookie(provider.id, remaining);
    let url = format!("{}{CAMERAS}", serve(&db.pool, provider).await);
    let mut preference = read_profile_preference(&url, &removed_cookie).await;
    preference["live_feeds"] = json!("paused");

    // The session check can still see the profile until this deletion commits, but the save
    // must wait for the row lock and then find that there is nothing left to update.
    let mut removal = db.pool.begin().await.expect("start the profile removal");
    let blocker: i32 =
        sqlx::query_scalar("delete from profiles where id = $1 returning pg_backend_pid()")
            .bind(removed)
            .fetch_one(&mut *removal)
            .await
            .expect("delete the profile without committing yet");
    let (status, ()) = tokio::join!(save(&url, &removed_cookie, &preference), async {
        wait_for_blocked_save(&db.pool, blocker).await;
        removal.commit().await.expect("commit the profile removal");
    });

    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(
        read_profile_preference(&url, &remaining_cookie).await,
        defaults(remaining)
    );
}

async fn wait_for_blocked_save(pool: &PgPool, blocker: i32) {
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let waiting: bool = sqlx::query_scalar(
                "select exists (
                    select 1 from pg_stat_activity
                    where datname = current_database() and wait_event_type = 'Lock'
                      and $1 = any(pg_blocking_pids(pid))
                )",
            )
            .bind(blocker)
            .fetch_one(pool)
            .await
            .expect("check whether Postgres is waiting for the profile removal");
            if waiting {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the camera save should reach Postgres and wait for the profile removal");
}

#[tokio::test]
async fn invalid_camera_settings_are_rejected_without_a_partial_save() {
    let db = common::database().await;
    let provider = common::test_provider();
    let profile = add_profile(&db.pool, "Ada").await;
    let cookie = profile_cookie(provider.id, profile);
    let url = format!("{}{CAMERAS}", serve(&db.pool, provider).await);
    let initial = defaults(profile);
    for (key, value) in [
        ("live_feeds", json!("always")),
        ("max_live_feeds", json!(0)),
        ("max_live_feeds", json!(17)),
        ("max_live_feeds", json!(2.5)),
        ("snapshot_interval_seconds", json!(20)),
        ("show_without_camera", json!("true")),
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
    let profile = add_profile(&db.pool, "Ada").await;
    // Each statement changes just one field on a valid row so another CHECK cannot mask it.
    for statement in [
        "update profiles set fleet_default_view = 'list' where id = $1",
        "update profiles set camera_live_feeds = 'always' where id = $1",
        "update profiles set camera_max_live_feeds = 0 where id = $1",
        "update profiles set camera_max_live_feeds = 17 where id = $1",
        "update profiles set camera_snapshot_interval_seconds = 20 where id = $1",
    ] {
        let Err(error) = sqlx::query(statement).bind(profile).execute(&db.pool).await else {
            panic!("Postgres accepted an invalid preference: {statement}");
        };
        assert_eq!(
            error
                .as_database_error()
                .and_then(|db_error| db_error.code())
                .as_deref(),
            Some("23514"),
            "{statement}: {error}"
        );
    }
}
