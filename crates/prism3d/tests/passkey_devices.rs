//! More than one passkey on a profile (ADR 0004): "Add a device" codes, recovery codes, and
//! renaming or removing a passkey, against the same software authenticator as the sign-in tests.

mod common;
mod passkey_support;

use passkey_support::*;
use reqwest::Method;
use reqwest::StatusCode;
use serde_json::Value;
use serde_json::json;

async fn device_code(app: &common::App, session: &str) -> String {
    let (status, made) = call(app, session, Method::POST, "/api/people/device-code", None).await;
    assert_eq!(status, StatusCode::CREATED);
    made["code"].as_str().unwrap().to_string()
}

/// The passkeys settings lists for the profile named `name`.
async fn passkeys_of(app: &common::App, session: &str, name: &str) -> Vec<Value> {
    let (_, people) = call(app, session, Method::GET, "/api/people", None).await;
    people["people"]
        .as_array()
        .unwrap()
        .iter()
        .find(|person| person["name"] == name)
        .map(|person| person["passkeys"].as_array().unwrap().clone())
        .unwrap_or_default()
}

#[tokio::test]
async fn an_add_a_device_code_puts_a_second_passkey_on_your_own_profile() {
    let db = common::database().await;
    let (app, mut laptop, ada) = ada_in(&db).await;
    let code = device_code(&app, &ada).await;

    let mut phone_browser = Browser::new(&app);
    // A device that already holds one of Ada's passkeys is asked not to make another over it.
    let (_, options) = phone_browser
        .post("/login/passkey/add/options", &json!({ "code": code }))
        .await;
    let held: Vec<Vec<u8>> = options["publicKey"]["excludeCredentials"]
        .as_array()
        .unwrap()
        .iter()
        .map(|credential| decode(&credential["id"]))
        .collect();
    assert_eq!(held, [laptop.credential_id.clone()]);
    let mut phone = Authenticator::new(&phone_browser.origin);
    assert_eq!(
        phone_browser.add(&mut phone, &code).await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        who(&app, phone_browser.session()).await.as_deref(),
        Some("Ada")
    );
    let labels: Vec<Value> = passkeys_of(&app, &ada, "Ada")
        .await
        .iter()
        .map(|passkey| passkey["label"].clone())
        .collect();
    assert_eq!(labels, [json!("Laptop"), json!("Phone")]);

    for key in [&mut laptop, &mut phone] {
        let mut later = Browser::new(&app);
        assert_eq!(later.sign_in(key).await, StatusCode::NO_CONTENT);
        assert_eq!(who(&app, later.session()).await.as_deref(), Some("Ada"));
    }
}

#[tokio::test]
async fn a_device_code_works_once_and_not_after_it_ends() {
    let db = common::database().await;
    let (app, _, ada) = ada_in(&db).await;
    let code = device_code(&app, &ada).await;
    let mut first = Browser::new(&app);
    let mut phone = Authenticator::new(&first.origin);
    assert_eq!(first.add(&mut phone, &code).await, StatusCode::NO_CONTENT);
    let mut second = Browser::new(&app);
    let mut tablet = Authenticator::new(&second.origin);
    assert_eq!(second.add(&mut tablet, &code).await, StatusCode::CONFLICT);

    let late = device_code(&app, &ada).await;
    sqlx::query(
        "update join_codes set expires_at = now() - interval '1 second' where kind = 'device'",
    )
    .execute(&db.host_pool)
    .await
    .unwrap();
    assert_eq!(second.add(&mut tablet, &late).await, StatusCode::CONFLICT);
    assert_eq!(passkeys_of(&app, &ada, "Ada").await.len(), 2);
}

#[tokio::test]
async fn a_device_code_cannot_make_a_new_profile_and_an_invite_cannot_add_a_passkey() {
    let db = common::database().await;
    let (app, _, ada) = ada_in(&db).await;
    let device = device_code(&app, &ada).await;
    let mut browser = Browser::new(&app);
    let mut key = Authenticator::new(&browser.origin);
    assert_eq!(
        browser.join(&mut key, &device, "Mallory").await,
        StatusCode::CONFLICT
    );

    let (_, invite) = call(&app, &ada, Method::POST, "/api/people/invites", None).await;
    let invite = invite["code"].as_str().unwrap();
    assert_eq!(browser.add(&mut key, invite).await, StatusCode::CONFLICT);
    assert_eq!(passkeys_of(&app, &ada, "Ada").await.len(), 1);
}

#[tokio::test]
async fn a_recovery_code_gives_someone_who_lost_every_passkey_their_profile_back() {
    let db = common::database().await;
    let (app, _, ada) = ada_in(&db).await;
    let (original, mut lost, grace) = grace_joins(&app, &ada).await;
    let path = format!("/api/people/{grace}/recovery-code");
    assert_eq!(
        call(&app, &ada, Method::POST, &path, None).await.0,
        StatusCode::FORBIDDEN
    );
    let pending = device_code(&app, &original).await;
    let (_, old) = call(&app, &original, Method::POST, &path, None).await;
    let (status, made) = call(&app, &original, Method::POST, &path, None).await;
    assert_eq!(status, StatusCode::CREATED);
    assert!(made["expires_at"].is_null());

    let mut new_phone = Browser::new(&app);
    let mut key = Authenticator::new(&new_phone.origin);
    assert_eq!(
        new_phone.add(&mut key, old["code"].as_str().unwrap()).await,
        StatusCode::CONFLICT
    );
    let code = made["code"].as_str().unwrap();
    assert_eq!(new_phone.add(&mut key, code).await, StatusCode::NO_CONTENT);
    assert_eq!(
        who(&app, new_phone.session()).await.as_deref(),
        Some("Grace")
    );

    assert_eq!(who(&app, Some(original)).await, None);
    let mut stale = Browser::new(&app);
    assert_eq!(stale.sign_in(&mut lost).await, StatusCode::FORBIDDEN);
    assert_eq!(stale.add(&mut key, code).await, StatusCode::CONFLICT);
    assert_eq!(stale.add(&mut key, &pending).await, StatusCode::CONFLICT);
}

#[tokio::test]
async fn removing_a_profile_withdraws_the_codes_made_for_it_and_by_it() {
    let db = common::database().await;
    let (app, _, ada) = ada_in(&db).await;
    let (grace_session, _, grace) = grace_joins(&app, &ada).await;
    let path = format!("/api/people/{grace}/recovery-code");
    let (_, for_grace) = call(&app, &grace_session, Method::POST, &path, None).await;
    let by_grace = device_code(&app, &grace_session).await;

    let removed = call(
        &app,
        &ada,
        Method::DELETE,
        &format!("/api/people/{grace}"),
        None,
    )
    .await;
    assert_eq!(removed.0, StatusCode::NO_CONTENT);
    let mut browser = Browser::new(&app);
    let mut key = Authenticator::new(&browser.origin);
    for code in [for_grace["code"].as_str().unwrap(), &by_grace] {
        assert_eq!(browser.add(&mut key, code).await, StatusCode::CONFLICT);
    }
}

#[tokio::test]
async fn the_last_passkey_stays_and_removing_another_ends_its_sessions() {
    let db = common::database().await;
    let (app, _, ada) = ada_in(&db).await;
    let only = passkeys_of(&app, &ada, "Ada").await[0]["id"].clone();
    let path = format!("/api/people/passkeys/{}", only.as_str().unwrap());
    assert_eq!(
        call(&app, &ada, Method::DELETE, &path, None).await.0,
        StatusCode::CONFLICT
    );

    let code = device_code(&app, &ada).await;
    let mut phone_browser = Browser::new(&app);
    let mut phone = Authenticator::new(&phone_browser.origin);
    assert_eq!(
        phone_browser.add(&mut phone, &code).await,
        StatusCode::NO_CONTENT
    );
    let phone_session = phone_browser.session().unwrap();
    let lost = passkeys_of(&app, &ada, "Ada").await[1]["id"].clone();
    let path = format!("/api/people/passkeys/{}", lost.as_str().unwrap());
    assert_eq!(
        call(&app, &ada, Method::DELETE, &path, None).await.0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(who(&app, Some(phone_session)).await, None);
    assert_eq!(who(&app, Some(ada)).await.as_deref(), Some("Ada"));
}

#[tokio::test]
async fn only_the_owner_can_remove_or_rename_a_passkey() {
    let db = common::database().await;
    let (app, _, ada) = ada_in(&db).await;
    let code = device_code(&app, &ada).await;
    let mut phone_browser = Browser::new(&app);
    let mut phone = Authenticator::new(&phone_browser.origin);
    assert_eq!(
        phone_browser.add(&mut phone, &code).await,
        StatusCode::NO_CONTENT
    );
    let (grace, _, _) = grace_joins(&app, &ada).await;
    let lost = passkeys_of(&app, &ada, "Ada").await[1]["id"].clone();
    let path = format!("/api/people/passkeys/{}", lost.as_str().unwrap());

    let renamed = json!({ "label": "Grace's now" });
    let by_grace = call(&app, &grace, Method::PATCH, &path, Some(renamed)).await;
    assert_eq!(by_grace.0, StatusCode::NOT_FOUND);
    let by_ada = call(
        &app,
        &ada,
        Method::PATCH,
        &path,
        Some(json!({ "label": "Old phone" })),
    )
    .await;
    assert_eq!(by_ada.0, StatusCode::NO_CONTENT);
    assert_eq!(
        passkeys_of(&app, &ada, "Ada").await[1]["label"],
        "Old phone"
    );

    assert_eq!(
        call(&app, &grace, Method::DELETE, &path, None).await.0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(passkeys_of(&app, &ada, "Ada").await.len(), 2);
    assert_eq!(
        call(&app, &ada, Method::DELETE, &path, None).await.0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(passkeys_of(&app, &ada, "Ada").await.len(), 1);
}

#[tokio::test]
async fn two_removals_at_once_leave_a_profile_its_last_passkey() {
    let db = common::database().await;
    let (app, _, ada) = ada_in(&db).await;
    let mut phone = Browser::new(&app);
    let mut key = Authenticator::new(&phone.origin);
    let code = device_code(&app, &ada).await;
    assert_eq!(phone.add(&mut key, &code).await, StatusCode::NO_CONTENT);
    let keys = passkeys_of(&app, &ada, "Ada").await;
    assert_eq!(keys.len(), 2);
    let [first, second] = [&keys[0], &keys[1]]
        .map(|passkey| format!("/api/people/passkeys/{}", passkey["id"].as_str().unwrap()));
    let session = phone.session().unwrap();
    let (one, two) = tokio::join!(
        call(&app, &ada, Method::DELETE, &first, None),
        call(&app, &session, Method::DELETE, &second, None),
    );
    let mut statuses = [one.0, two.0];
    statuses.sort();
    assert_eq!(statuses, [StatusCode::NO_CONTENT, StatusCode::CONFLICT]);
    let remaining = if one.0 == StatusCode::CONFLICT {
        &ada
    } else {
        &session
    };
    assert_eq!(passkeys_of(&app, remaining, "Ada").await.len(), 1);
}

#[tokio::test]
async fn two_people_cannot_remove_each_others_passkeys_even_concurrently() {
    let db = common::database().await;
    let (app, _, ada) = ada_in(&db).await;
    let (grace, _, _) = grace_joins(&app, &ada).await;
    for session in [&ada, &grace] {
        let code = device_code(&app, session).await;
        let mut browser = Browser::new(&app);
        let mut key = Authenticator::new(&browser.origin);
        assert_eq!(browser.add(&mut key, &code).await, StatusCode::NO_CONTENT);
    }
    let spare =
        |keys: Vec<Value>| format!("/api/people/passkeys/{}", keys[1]["id"].as_str().unwrap());
    let graces = spare(passkeys_of(&app, &grace, "Grace").await);
    let adas = spare(passkeys_of(&app, &ada, "Ada").await);
    let (one, two) = tokio::join!(
        call(&app, &ada, Method::DELETE, &graces, None),
        call(&app, &grace, Method::DELETE, &adas, None),
    );
    assert_eq!([one.0, two.0], [StatusCode::NO_CONTENT; 2]);
    assert_eq!(passkeys_of(&app, &ada, "Ada").await.len(), 2);
    assert_eq!(passkeys_of(&app, &grace, "Grace").await.len(), 2);
}

#[tokio::test]
async fn a_passkey_made_to_join_cannot_be_added_with_it_and_one_made_to_add_cannot_join() {
    let db = common::database().await;
    let (app, _, ada) = ada_in(&db).await;
    let (_, invite) = call(&app, &ada, Method::POST, "/api/people/invites", None).await;
    let device = device_code(&app, &ada).await;
    let crossed = [
        (
            "/login/passkey/join/options",
            json!({ "code": invite["code"], "name": "Grace" }),
            "/login/passkey/add",
        ),
        (
            "/login/passkey/add/options",
            json!({ "code": device }),
            "/login/passkey/join",
        ),
    ];
    for (begin, code, finish) in crossed {
        let mut browser = Browser::new(&app);
        let mut key = Authenticator::new(&browser.origin);
        let (status, options) = browser.post(begin, &code).await;
        assert_eq!(status, StatusCode::OK);
        let credential = key.create(&options);
        let (status, refusal) = browser
            .post(finish, &json!({ "credential": credential }))
            .await;
        assert_eq!(
            (status, refusal),
            (StatusCode::FORBIDDEN, json!({ "error": "denied" }))
        );
        assert_eq!(browser.session(), None);
    }
    let (_, people) = call(&app, &ada, Method::GET, "/api/people", None).await;
    assert_eq!(people["people"].as_array().unwrap().len(), 1);
    assert_eq!(passkeys_of(&app, &ada, "Ada").await.len(), 1);
}
