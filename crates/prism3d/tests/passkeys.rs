//! Passkeys (ADR 0004), checked against a software authenticator that makes real P-256 keys and
//! signatures, the way a browser's passkey would.

mod common;
mod passkey_support;

use common::Options;
use passkey_support::*;
use reqwest::StatusCode;
use serde_json::Value;
use serde_json::json;

#[tokio::test]
async fn the_setup_code_makes_a_profile_whose_passkey_signs_in_later() {
    let db = common::database().await;
    let (app, mut passkey, session) = ada_in(&db).await;
    assert_eq!(who(&app, Some(session)).await.as_deref(), Some("Ada"));

    let mut later = Browser::new(&app);
    assert_eq!(later.sign_in(&mut passkey).await, StatusCode::NO_CONTENT);
    assert_eq!(who(&app, later.session()).await.as_deref(), Some("Ada"));
}

#[tokio::test]
async fn the_proxy_gets_a_profile_from_a_valid_prism3d_passkey_session() {
    let db = common::database().await;
    let (app, mut passkey, _) = ada_in(&db).await;
    let mut browser = Browser::new(&app);
    assert_eq!(browser.sign_in(&mut passkey).await, StatusCode::NO_CONTENT);
    let check = |path: &str| {
        common::client()
            .get(format!("{}/api/session/{path}", app.url))
            .header("Cookie", browser.session().expect("passkey session"))
            .send()
    };
    let profile = sqlx::query_scalar::<_, uuid::Uuid>("select id from profiles where name = 'Ada'")
        .fetch_one(&db.host_pool)
        .await
        .expect("passkey profile");
    let checks = ["check?require_profile=true", "profile"];
    for path in checks {
        let accepted = check(path).await.expect("session check");
        assert_eq!(accepted.status(), StatusCode::NO_CONTENT);
        assert_eq!(accepted.headers()["X-Prism3D-Profile"], profile.to_string());
    }

    // Check session expiry once the stored credential is gone, independently of the People UI.
    sqlx::query("delete from passkeys where profile_id = $1")
        .bind(profile)
        .execute(&db.host_pool)
        .await
        .expect("revoke credential");
    for path in checks {
        let refused = check(path).await.expect("session check after revocation");
        assert_eq!(refused.status(), StatusCode::UNAUTHORIZED);
        assert!(!refused.headers().contains_key("X-Prism3D-Profile"));
    }
}

#[tokio::test]
async fn projects_still_requires_a_valid_session_in_an_open_workshop() {
    let db = common::database().await;
    let (app, _, session) = ada_in(&db).await;
    sqlx::query("update sign_in_policy set required = false")
        .execute(&db.host_pool)
        .await
        .expect("turn off sign-in");

    let profile = sqlx::query_scalar::<_, uuid::Uuid>("select id from profiles where name = 'Ada'")
        .fetch_one(&db.host_pool)
        .await
        .expect("passkey profile");
    let url = format!("{}/api/session/profile", app.url);
    let request = || {
        common::client()
            .get(&url)
            .header("X-Prism3D-Profile", uuid::Uuid::new_v4().to_string())
    };
    for denied in [
        request(),
        request().header("Cookie", "prism3d_session=invalid"),
    ] {
        let response = denied.send().await.expect("profile check");
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        assert!(!response.headers().contains_key("X-Prism3D-Profile"));
    }
    let accepted = request()
        .header("Cookie", &session)
        .send()
        .await
        .expect("signed in");
    assert_eq!(accepted.status(), StatusCode::NO_CONTENT);
    assert_eq!(accepted.headers()["X-Prism3D-Profile"], profile.to_string());

    // Filament client management still requires workshop-wide sign-in (ADR 0021).
    let url = format!("{}/api/session/check?require_profile=true", app.url);
    let response = common::client()
        .get(url)
        .header("Cookie", session)
        .send()
        .await
        .expect("session check");
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    assert!(!response.headers().contains_key("X-Prism3D-Profile"));
}

#[tokio::test]
async fn an_open_workshop_still_shows_the_sign_in_page() {
    let db = common::database().await;
    let app = common::serve(&db).await;
    let page = common::client()
        .get(format!("{}/login", app.url))
        .send()
        .await
        .unwrap();
    assert_eq!(page.status(), StatusCode::OK, "setting up starts here");
}

#[tokio::test]
async fn with_passkeys_offered_the_sign_in_page_does_not_skip_to_the_only_provider() {
    let db = common::database().await;
    let options = Options {
        providers: vec![common::test_provider()],
        ..Options::default()
    };
    let app = common::serve_with(&db, options).await;
    sqlx::query("insert into profiles (id, name) values ($1, 'Ada')")
        .bind(uuid::Uuid::new_v4())
        .execute(&db.host_pool)
        .await
        .unwrap();
    let page = common::client()
        .get(format!("{}/login", app.url))
        .send()
        .await
        .unwrap();
    assert_eq!(
        page.status(),
        StatusCode::OK,
        "the passkey is offered beside it"
    );
}

/// Options no ceremony began, for answers the workshop must refuse.
fn made_up_options() -> Value {
    json!({ "publicKey": {
        "challenge": "AAAA",
        "rpId": "localhost",
        "rp": { "id": "localhost" },
        "user": { "id": "AAAA" },
    } })
}

#[tokio::test]
async fn a_join_needs_a_name_its_own_ceremony_and_a_passkey_made_for_it() {
    let db = common::database().await;
    let app = common::serve(&db).await;
    let code = setup_code(&db).await;
    let mut key = Authenticator::new(&app.state.public_url);
    let mut browser = Browser::new(&app);

    let unnamed = json!({ "code": code, "name": " " });
    let (status, body) = browser.post("/login/passkey/join/options", &unnamed).await;
    assert_eq!(
        (status, body["error"].as_str()),
        (StatusCode::BAD_REQUEST, Some("name"))
    );

    let stray = json!({ "credential": key.create(&made_up_options()) });
    assert_eq!(
        browser.post("/login/passkey/join", &stray).await.0,
        StatusCode::FORBIDDEN
    );

    let named = json!({ "code": code, "name": "Ada" });
    assert_eq!(
        browser.post("/login/passkey/join/options", &named).await.0,
        StatusCode::OK
    );
    let elsewhere = json!({ "credential": key.create(&made_up_options()) });
    assert_eq!(
        browser.post("/login/passkey/join", &elsewhere).await.0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(who(&app, browser.session()).await, None);
}

#[tokio::test]
async fn a_passkey_that_names_no_profile_signs_no_one_in() {
    let db = common::database().await;
    let (app, _, _) = ada_in(&db).await;
    let mut stranger = Authenticator::new(&app.state.public_url);
    let mut browser = Browser::new(&app);
    let (status, options) = browser.post("/login/passkey/options", &json!({})).await;
    assert_eq!(status, StatusCode::OK);
    // A key that was never made here holds no user handle to name a profile by.
    let answer = stranger.get(&options);
    let (status, body) = browser.post("/login/passkey", &answer).await;
    assert_eq!(
        (status, body["error"].as_str()),
        (StatusCode::FORBIDDEN, Some("denied"))
    );
    assert_eq!(who(&app, browser.session()).await, None);
}

#[tokio::test]
async fn a_used_code_makes_no_second_profile() {
    let db = common::database().await;
    let app = common::serve(&db).await;
    let code = setup_code(&db).await;
    let mut first = Browser::new(&app);
    let mut ada = Authenticator::new(&first.origin);
    assert_eq!(
        first.join(&mut ada, &code, "Ada").await,
        StatusCode::NO_CONTENT
    );

    let mut second = Browser::new(&app);
    let mut grace = Authenticator::new(&second.origin);
    assert_eq!(
        second.join(&mut grace, &code, "Grace").await,
        StatusCode::CONFLICT
    );
}

#[tokio::test]
async fn two_browsers_racing_one_code_make_one_profile() {
    let db = common::database().await;
    let app = common::serve(&db).await;
    let code = setup_code(&db).await;
    let mut first = Browser::new(&app);
    let mut second = Browser::new(&app);
    let mut ada = Authenticator::new(&first.origin);
    let mut grace = Authenticator::new(&second.origin);
    let (_, ada_options) = first
        .post(
            "/login/passkey/join/options",
            &json!({ "code": code, "name": "Ada" }),
        )
        .await;
    let (_, grace_options) = second
        .post(
            "/login/passkey/join/options",
            &json!({ "code": code, "name": "Grace" }),
        )
        .await;

    let ada_key = json!({ "credential": ada.create(&ada_options) });
    let grace_key = json!({ "credential": grace.create(&grace_options) });
    assert_eq!(
        first.post("/login/passkey/join", &ada_key).await.0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        second.post("/login/passkey/join", &grace_key).await.0,
        StatusCode::CONFLICT
    );
    let profiles: i64 = sqlx::query_scalar("select count(*) from profiles")
        .fetch_one(&db.host_pool)
        .await
        .unwrap();
    assert_eq!(profiles, 1);
}

#[tokio::test]
async fn a_signed_challenge_signs_in_once() {
    let db = common::database().await;
    // A synced passkey has no counter to compare, so only the ceremony itself can refuse a replay.
    let (app, mut passkey, _) = ada_with(&db, true).await;
    let mut browser = Browser::new(&app);
    let (_, options) = browser.post("/login/passkey/options", &json!({})).await;
    let credential = passkey.get(&options);
    let ceremony = browser.cookies.clone();

    assert_eq!(
        browser.post("/login/passkey", &credential).await.0,
        StatusCode::NO_CONTENT
    );
    let mut replay = Browser::new(&app);
    replay.cookies = ceremony;
    assert_eq!(
        replay.post("/login/passkey", &credential).await.0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(replay.session(), None);
}

#[tokio::test]
async fn a_passkey_the_workshop_does_not_hold_is_refused() {
    let db = common::database().await;
    let (app, _, _) = ada_in(&db).await;
    let mut browser = Browser::new(&app);
    let mut stranger = Authenticator::new(&browser.origin);
    stranger.user = uuid::Uuid::new_v4().as_bytes().to_vec();
    assert_eq!(browser.sign_in(&mut stranger).await, StatusCode::FORBIDDEN);
    assert_eq!(browser.session(), None);
}

#[tokio::test]
async fn a_passkey_signed_for_another_site_is_refused() {
    let db = common::database().await;
    let (app, mut passkey, _) = ada_in(&db).await;
    let mut browser = Browser::new(&app);
    let (_, mut options) = browser.post("/login/passkey/options", &json!({})).await;
    options["publicKey"]["rpId"] = json!("elsewhere.example");
    let credential = passkey.get(&options);
    assert_eq!(
        browser.post("/login/passkey", &credential).await.0,
        StatusCode::FORBIDDEN
    );
}

#[tokio::test]
async fn removing_a_passkey_ends_the_sessions_it_signed_in() {
    let db = common::database().await;
    let (app, _, session) = ada_in(&db).await;
    sqlx::query("delete from passkeys")
        .execute(&db.host_pool)
        .await
        .unwrap();
    assert_eq!(who(&app, Some(session)).await, None);
}

#[tokio::test]
async fn sign_in_can_be_required_with_passkeys_and_no_provider() {
    let db = common::database().await;
    let (app, _, session) = ada_in(&db).await;
    assert!(app.host.providers.is_empty());
    let anonymous = common::client()
        .get(format!("{}/api/people", app.url))
        .send()
        .await
        .unwrap();
    assert_eq!(anonymous.status(), StatusCode::UNAUTHORIZED);
    assert!(who(&app, Some(session)).await.is_some());
}

#[tokio::test]
async fn at_a_bare_address_there_are_no_passkeys_and_sign_in_stays_off() {
    let db = common::database().await;
    let options = Options {
        bare_address: true,
        ..Options::default()
    };
    let app = common::serve_with(&db, options).await;
    let choices: Value = common::client()
        .get(format!("{}/api/sign-in", app.url))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(choices["passkeys"], false);
    let mut browser = Browser::new(&app);
    let (status, _) = browser.post("/login/passkey/options", &json!({})).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let mut key = Authenticator::new(&app.state.public_url);
    let signed = key.get(&made_up_options());
    let made = key.create(&made_up_options());
    let join = json!({ "code": setup_code(&db).await, "name": "Ada" });
    for (path, body) in [
        ("/login/passkey", signed),
        ("/login/passkey/join/options", join),
        ("/login/passkey/join", json!({ "credential": made })),
    ] {
        assert_eq!(
            browser.post(path, &body).await.0,
            StatusCode::NOT_FOUND,
            "{path}"
        );
    }

    let required = common::client()
        .post(format!("{}/api/sign-in-policy", app.url))
        .json(&json!({ "required": true }))
        .send()
        .await
        .unwrap();
    assert_eq!(required.status(), StatusCode::CONFLICT);
}

#[tokio::test]
async fn someone_with_only_a_passkey_counts_as_someone_who_can_still_sign_in() {
    let db = common::database().await;
    let (app, _, ada) = ada_in(&db).await;
    let mut browser = Browser::new(&app);
    let invite = common::client()
        .post(format!("{}/api/people/invites", app.url))
        .header("cookie", &ada)
        .send()
        .await
        .unwrap();
    let code = invite.json::<Value>().await.unwrap()["code"]
        .as_str()
        .unwrap()
        .to_string();
    let mut grace_key = Authenticator::new(&browser.origin);
    assert_eq!(
        browser.join(&mut grace_key, &code, "Grace").await,
        StatusCode::NO_CONTENT
    );
    let grace: String = sqlx::query_scalar("select id::text from profiles where name = 'Grace'")
        .fetch_one(&db.host_pool)
        .await
        .unwrap();

    let removed = common::client()
        .delete(format!("{}/api/people/{grace}", app.url))
        .header("cookie", &ada)
        .send()
        .await
        .unwrap();
    assert_eq!(removed.status(), StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn removing_someone_withdraws_the_invites_they_made() {
    let db = common::database().await;
    let (app, _, ada) = ada_in(&db).await;
    let invite = |session: String| {
        common::client()
            .post(format!("{}/api/people/invites", app.url))
            .header("cookie", session)
            .send()
    };
    let code = invite(ada.clone())
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap()["code"]
        .as_str()
        .unwrap()
        .to_string();
    let mut browser = Browser::new(&app);
    let mut grace_key = Authenticator::new(&browser.origin);
    assert_eq!(
        browser.join(&mut grace_key, &code, "Grace").await,
        StatusCode::NO_CONTENT
    );
    let grace = browser.session().unwrap();
    assert_eq!(invite(grace).await.unwrap().status(), StatusCode::FORBIDDEN);
    let grace_id: uuid::Uuid = sqlx::query_scalar("select id from profiles where name='Grace'")
        .fetch_one(&db.host_pool)
        .await
        .unwrap();
    let mut headers = axum::http::HeaderMap::new();
    headers.insert("cookie", ada.parse().unwrap());
    prism3d::permissions::change(
        &app.host,
        &headers,
        grace_id,
        0,
        prism3d::permissions::Grant::Admin,
    )
    .await
    .unwrap();
    let mut promoted = Browser::new(&app);
    assert_eq!(
        promoted.sign_in(&mut grace_key).await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        invite(promoted.session().unwrap()).await.unwrap().status(),
        StatusCode::CREATED
    );
    assert_eq!(
        invite(ada.clone()).await.unwrap().status(),
        StatusCode::CREATED
    );
    let removed = common::client()
        .delete(format!("{}/api/people/{grace_id}", app.url))
        .header("cookie", &ada)
        .send()
        .await
        .unwrap();
    assert_eq!(removed.status(), StatusCode::NO_CONTENT);
    let invites: i64 = sqlx::query_scalar("select count(*) from join_codes where kind = 'invite'")
        .fetch_one(&db.host_pool)
        .await
        .unwrap();
    assert_eq!(invites, 1, "only Ada's invite is left");
}

#[tokio::test]
async fn a_passkey_cannot_claim_someone_elses_profile() {
    let db = common::database().await;
    let (app, ada_key, ada) = ada_in(&db).await;
    let code = common::client()
        .post(format!("{}/api/people/invites", app.url))
        .header("cookie", &ada)
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap()["code"]
        .as_str()
        .unwrap()
        .to_string();
    let mut browser = Browser::new(&app);
    let mut grace_key = Authenticator::new(&browser.origin);
    assert_eq!(
        browser.join(&mut grace_key, &code, "Grace").await,
        StatusCode::NO_CONTENT
    );

    // The user handle is not signed, so Grace's passkey can name Ada's profile.
    grace_key.user = ada_key.user.clone();
    let mut impostor = Browser::new(&app);
    assert_eq!(
        impostor.sign_in(&mut grace_key).await,
        StatusCode::FORBIDDEN
    );
    assert_eq!(impostor.session(), None);
}
