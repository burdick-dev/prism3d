use chrono::{DateTime, Utc};
use tokio::sync::RwLock;

use super::*;
use crate::database::Pool::{Postgres, Sqlite};
use crate::test_database::sql;

#[tokio::test]
async fn save_verifies_before_creating_or_replacing_a_connection() {
    let db = database().await;
    let api = ApiClient::start(&db.pool, Some(fixture_vault())).await;
    let empty = api.settings(PROFILE).await;
    for (key, expected) in [
        ("bad-key", StatusCode::UNPROCESSABLE_ENTITY),
        ("quota-exhausted", StatusCode::TOO_MANY_REQUESTS),
    ] {
        assert_eq!(api.save("brave", key).await, expected);
        assert_eq!(api.settings(PROFILE).await, empty);
    }

    assert_eq!(api.save("brave", SEARCH_KEY).await, StatusCode::NO_CONTENT);
    let saved = api.settings(PROFILE).await;
    assert_connected(&saved["providers"][1]);
    assert_eq!(api.test("tavily").await, StatusCode::CONFLICT);
    assert_eq!(
        api.edit(json!({"action":"save_provider","provider":"brave"}))
            .await,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    for (key, expected) in [
        ("bad-key", StatusCode::UNPROCESSABLE_ENTITY),
        ("quota-exhausted", StatusCode::TOO_MANY_REQUESTS),
        ("provider-unavailable", StatusCode::BAD_GATEWAY),
        ("unrecognized-reply", StatusCode::BAD_GATEWAY),
        ("oversized-reply", StatusCode::BAD_GATEWAY),
    ] {
        assert_eq!(api.save("brave", key).await, expected, "save case: {key}");
        assert_eq!(api.settings(PROFILE).await, saved);
    }
    assert_eq!(api.test("brave").await, StatusCode::NO_CONTENT);
    assert_eq!(
        api.save("brave", "valid-empty-reply").await,
        StatusCode::NO_CONTENT
    );
}

#[tokio::test]
async fn previously_saved_credentials_stay_unchecked_until_the_first_test() {
    let db = database().await;
    let vault = fixture_vault();
    let api = ApiClient::start(&db.pool, Some(vault.clone())).await;
    let profile = PROFILE.parse().unwrap();
    let credential = vault.seal(profile, "brave", SEARCH_KEY).unwrap();
    sql!(
        &db.pool,
        query,
        "insert into discover_credentials (profile_id, provider, credential) values ($1, 'brave', $2)",
        [profile, credential],
        execute
    )
    .unwrap();
    let before = api.brave().await;
    assert_eq!(before["has_api_key"], true);
    assert_eq!(before["key_needs_replacement"], false);
    assert_eq!(before["connection_revision"], "0");
    assert_unchecked(&before);
    assert_eq!(api.test("brave").await, StatusCode::NO_CONTENT);
    let after = api.brave().await;
    assert_connected(&after);
    let checked_at: DateTime<Utc> = sql!(
        &db.pool,
        query_scalar,
        "select checked_at from discover_credentials",
        [],
        fetch_one
    )
    .unwrap();
    assert_eq!(after["checked_at"], checked_at.timestamp());
    assert_eq!(after["connection_revision"], before["connection_revision"]);
}

async fn brave_response(
    State(status): State<Arc<RwLock<StatusCode>>>,
    headers: HeaderMap,
) -> (StatusCode, Json<Value>) {
    if headers["X-Subscription-Token"] != SEARCH_KEY {
        return (StatusCode::UNAUTHORIZED, Json(json!({"error":"bad key"})));
    }
    let status = *status.read().await;
    if status == StatusCode::TOO_MANY_REQUESTS {
        return (
            status,
            Json(json!({"error":"limit reached","key":SEARCH_KEY})),
        );
    }
    (status, Json(json!({"web":{"results":[]}})))
}

async fn connected_brave(pool: &Pool) -> (ApiClient, Arc<RwLock<StatusCode>>) {
    let status = Arc::new(RwLock::new(StatusCode::OK));
    let routes = Router::new()
        .route("/brave", get(brave_response))
        .route("/tavily", post(tavily))
        .with_state(status.clone());
    let api = ApiClient::with_providers(pool, Some(fixture_vault()), routes).await;
    assert_eq!(api.save("brave", SEARCH_KEY).await, StatusCode::NO_CONTENT);
    (api, status)
}

#[tokio::test]
async fn a_transient_error_does_not_block_default_assignment_but_a_refused_key_does() {
    let db = database().await;
    let (api, status) = connected_brave(&db.pool).await;
    *status.write().await = StatusCode::SERVICE_UNAVAILABLE;
    assert_eq!(api.test("brave").await, StatusCode::BAD_GATEWAY);
    assert_eq!(api.brave().await["key_refused"], false);
    assert_eq!(
        api.choose_default(PROFILE, Some("brave")).await,
        StatusCode::NO_CONTENT
    );

    *status.write().await = StatusCode::UNAUTHORIZED;
    assert_eq!(api.test("brave").await, StatusCode::UNPROCESSABLE_ENTITY);
    let refused = api.settings(PROFILE).await;
    assert_eq!(refused["default_provider"], "brave");
    assert_eq!(refused["providers"][1]["key_refused"], true);
    assert_eq!(
        api.choose_default(PROFILE, Some("brave")).await,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(
        api.choose_default(PROFILE, None).await,
        StatusCode::NO_CONTENT
    );

    *status.write().await = StatusCode::OK;
    assert_eq!(api.test("brave").await, StatusCode::NO_CONTENT);
    assert_eq!(api.brave().await["key_refused"], false);
    assert_eq!(
        api.choose_default(PROFILE, Some("brave")).await,
        StatusCode::NO_CONTENT
    );
}

#[tokio::test]
async fn missing_or_rotated_vault_masks_saved_health_without_changing_it() {
    let db = database().await;
    let (original, status) = connected_brave(&db.pool).await;
    *status.write().await = StatusCode::SERVICE_UNAVAILABLE;
    assert_eq!(original.test("brave").await, StatusCode::BAD_GATEWAY);
    let saved = original.brave().await;
    assert_eq!(saved["key_needs_replacement"], false);
    assert!(saved["connection_error"].is_string());
    assert!(saved["checked_at"].is_i64());

    let missing = ApiClient::start(&db.pool, None).await;
    let settings = missing.settings(PROFILE).await;
    let choice = &settings["providers"][1];
    assert_eq!(settings["credentials_available"], false);
    assert_eq!(choice["has_api_key"], true);
    assert_eq!(choice["key_needs_replacement"], false);
    assert_unchecked(choice);
    assert_eq!(
        missing.search("clip").await.status(),
        StatusCode::SERVICE_UNAVAILABLE
    );
    assert_eq!(missing.test("brave").await, StatusCode::SERVICE_UNAVAILABLE);

    let rotated = ApiClient::start(&db.pool, Some(fixture_vault())).await;
    let settings = rotated.settings(PROFILE).await;
    let choice = &settings["providers"][1];
    assert_eq!(settings["credentials_available"], true);
    assert_eq!(choice["has_api_key"], true);
    assert_eq!(choice["key_needs_replacement"], true);
    assert_unchecked(choice);
    assert_eq!(rotated.search("clip").await.status(), StatusCode::CONFLICT);
    assert_eq!(rotated.test("brave").await, StatusCode::CONFLICT);
    assert_eq!(original.brave().await, saved);
    assert_eq!(
        rotated.save("brave", SEARCH_KEY).await,
        StatusCode::NO_CONTENT
    );
    assert_connected(&rotated.brave().await);
}

#[tokio::test]
async fn draft_checks_and_rate_limits_leave_saved_health_untouched() {
    let db = database().await;
    let (api, status) = connected_brave(&db.pool).await;
    let connected = api.brave().await;
    assert_connected(&connected);
    let draft = json!({"provider":"brave","api_key":"bad-key"});
    assert_eq!(
        api.post("test", draft).await.status(),
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(api.brave().await, connected);

    *status.write().await = StatusCode::TOO_MANY_REQUESTS;
    assert_eq!(api.test("brave").await, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(api.brave().await, connected);
    let response = api.search("clip").await;
    assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
    assert!(response.bytes().await.unwrap().is_empty());
    assert_eq!(api.brave().await, connected);

    // A limit must not clear a prior error either, even within the same clock second.
    *status.write().await = StatusCode::UNAUTHORIZED;
    assert_eq!(api.test("brave").await, StatusCode::UNPROCESSABLE_ENTITY);
    let rejected = api.brave().await;
    *status.write().await = StatusCode::TOO_MANY_REQUESTS;
    assert_eq!(api.test("brave").await, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(api.brave().await, rejected);
}

#[tokio::test]
async fn saved_checks_and_searches_report_distinct_errors_only_for_the_selected_provider() {
    let db = database().await;
    let (api, status) = connected_brave(&db.pool).await;
    assert_eq!(api.save("tavily", TAVILY_KEY).await, StatusCode::NO_CONTENT);
    let saved = api.settings(PROFILE).await;
    let brave = &saved["providers"][1];
    let tavily = &saved["providers"][2];
    assert_connected(brave);
    assert_connected(tavily);
    *status.write().await = StatusCode::SERVICE_UNAVAILABLE;
    assert_eq!(api.test("brave").await, StatusCode::BAD_GATEWAY);
    assert_eq!(
        api.brave().await["connection_error"],
        "The search provider could not be reached."
    );

    *status.write().await = StatusCode::UNAUTHORIZED;
    assert_eq!(api.test("brave").await, StatusCode::UNPROCESSABLE_ENTITY);
    let rejected = api.brave().await;
    assert_eq!(
        rejected["connection_error"],
        "The provider rejected the saved API key."
    );
    assert_eq!(rejected["has_api_key"], true);
    assert_eq!(api.settings(PROFILE).await["providers"][2], *tavily);

    *status.write().await = StatusCode::OK;
    assert_eq!(api.test("brave").await, StatusCode::NO_CONTENT);
    assert_connected(&api.brave().await);
    *status.write().await = StatusCode::CREATED;
    assert_eq!(api.search("clip").await.status(), StatusCode::BAD_GATEWAY);
    assert_eq!(
        api.brave().await["connection_error"],
        "The search provider did not return a usable response."
    );

    *status.write().await = StatusCode::UNAUTHORIZED;
    assert_eq!(
        api.search("clip").await.status(),
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let rejected = api.brave().await;
    assert_eq!(
        rejected["connection_error"],
        "The provider rejected the saved API key."
    );
    assert_eq!(
        rejected["connection_revision"],
        brave["connection_revision"]
    );
    assert_eq!(api.remove(brave).await, StatusCode::NO_CONTENT);
    let removed = api.settings(PROFILE).await;
    assert_unchecked(&removed["providers"][1]);
    assert_eq!(removed["providers"][2], *tavily);
}

#[tokio::test]
async fn hosted_search_distinguishes_provider_setup_from_a_temporary_failure() {
    let db = database().await;
    let (api, status) = connected_brave(&db.pool).await;
    *status.write().await = StatusCode::SERVICE_UNAVAILABLE;
    let unavailable = api.search("clip").await;
    assert_eq!(unavailable.status(), StatusCode::BAD_GATEWAY);
    assert!(unavailable.bytes().await.unwrap().is_empty());

    *status.write().await = StatusCode::UNAUTHORIZED;
    let rejected = api.search("clip").await;
    let setup = json!({"code":"search_provider_setup_required"});
    assert_eq!(rejected.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(rejected.json::<Value>().await.unwrap(), setup);
    let refused = api.brave().await;
    assert_eq!(refused["key_refused"], true);

    *status.write().await = StatusCode::OK;
    let still_refused = api.search("clip").await;
    assert_eq!(still_refused.status(), StatusCode::CONFLICT);
    assert_eq!(still_refused.json::<Value>().await.unwrap(), setup);
    assert_eq!(api.brave().await, refused);
    assert_eq!(api.test("brave").await, StatusCode::NO_CONTENT);
    assert_eq!(api.search("clip").await.status(), StatusCode::OK);

    assert_eq!(api.remove(&refused).await, StatusCode::NO_CONTENT);
    let removed = api.search("clip").await;
    assert_eq!(removed.status(), StatusCode::CONFLICT);
    assert_eq!(removed.json::<Value>().await.unwrap(), setup);
}

#[tokio::test]
async fn invalid_and_operator_only_searches_do_not_change_a_saved_error() {
    let db = database().await;
    let (api, status) = connected_brave(&db.pool).await;
    *status.write().await = StatusCode::SERVICE_UNAVAILABLE;
    assert_eq!(api.test("brave").await, StatusCode::BAD_GATEWAY);
    let unavailable = api.brave().await;
    *status.write().await = StatusCode::OK;
    assert_eq!(
        api.search("").await.status(),
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let invalid_page =
        json!({"provider":"brave","query":"clip","domains":["printables.com"],"page":0});
    assert_eq!(
        api.post("search", invalid_page).await.status(),
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let response = api.search(&"a ".repeat(80)).await;
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        response.json::<Value>().await.unwrap(),
        json!({"code":"scope_too_long"})
    );
    assert_eq!(api.search("!!g").await.status(), StatusCode::OK);
    assert_eq!(api.brave().await, unavailable);
}

#[tokio::test]
async fn a_failed_health_write_does_not_hide_a_successful_test_or_search() -> Result<(), sqlx::Error>
{
    let db = database().await;
    let (api, status) = connected_brave(&db.pool).await;
    *status.write().await = StatusCode::SERVICE_UNAVAILABLE;
    assert_eq!(api.test("brave").await, StatusCode::BAD_GATEWAY);
    let unavailable = api.brave().await;

    // Reject new health writes in this database without invalidating existing rows.
    match &db.pool {
        Postgres(pool) => {
            sqlx::query(
                "alter table discover_credentials add check (last_check_attempt is null) not valid",
            )
            .execute(pool)
            .await?;
        }
        Sqlite(pool) => {
            sqlx::query(
                "create trigger reject_new_health before update of last_check_attempt
                 on discover_credentials when new.last_check_attempt is not null
                 begin select raise(abort, 'fixture rejects new health writes'); end",
            )
            .execute(&pool.pool)
            .await?;
        }
    }
    *status.write().await = StatusCode::OK;
    assert_eq!(api.test("brave").await, StatusCode::NO_CONTENT);
    assert_eq!(api.search("clip").await.status(), StatusCode::OK);
    assert_eq!(api.brave().await, unavailable);
    Ok(())
}
