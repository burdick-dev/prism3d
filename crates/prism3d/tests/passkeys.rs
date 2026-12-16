//! Passkeys (ADR 0004), checked against a software authenticator that makes real P-256 keys and
//! signatures, the way a browser's passkey would.

mod common;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use common::App;
use common::Database;
use common::Options;
use p256::ecdsa::Signature;
use p256::ecdsa::SigningKey;
use p256::ecdsa::signature::Signer;
use reqwest::StatusCode;
use serde_json::Value;
use serde_json::json;
use sha2::Digest;
use sha2::Sha256;

/// One passkey, held the way a phone or password manager holds it.
struct Authenticator {
    key: SigningKey,
    credential_id: Vec<u8>,
    user: Vec<u8>,
    counter: u32,
    /// A synced passkey, such as one in iCloud Keychain, always reports a counter of zero.
    synced: bool,
    origin: String,
}

impl Authenticator {
    fn new(origin: &str) -> Self {
        let mut secret = [0u8; 32];
        getrandom::fill(&mut secret).unwrap();
        let mut credential_id = vec![0u8; 16];
        getrandom::fill(&mut credential_id).unwrap();
        Authenticator {
            key: SigningKey::from_slice(&secret).unwrap(),
            credential_id,
            user: Vec::new(),
            counter: 0,
            synced: false,
            origin: origin.to_string(),
        }
    }

    /// Answers `navigator.credentials.create` with a passkey for the user the options name.
    fn create(&mut self, options: &Value) -> Value {
        let options = &options["publicKey"];
        self.user = decode(&options["user"]["id"]);
        let client_data = self.client_data("webauthn.create", &options["challenge"]);
        let point = self.key.verifying_key().to_sec1_point(false);
        let point = point.as_bytes();
        let mut cose = vec![0xa5, 0x01, 0x02, 0x03, 0x26, 0x20, 0x01, 0x21, 0x58, 0x20];
        cose.extend(&point[1..33]);
        cose.extend([0x22, 0x58, 0x20]);
        cose.extend(&point[33..65]);
        let mut auth_data = self.auth_data(options["rp"]["id"].as_str().unwrap(), 0x45);
        auth_data.extend([0u8; 16]);
        auth_data.extend((self.credential_id.len() as u16).to_be_bytes());
        auth_data.extend(&self.credential_id);
        auth_data.extend(cose);
        let mut attestation = vec![0xa3];
        attestation.extend(text("fmt"));
        attestation.extend(text("none"));
        attestation.extend(text("attStmt"));
        attestation.push(0xa0);
        attestation.extend(text("authData"));
        attestation.extend(bytes(&auth_data));
        json!({
            "id": URL_SAFE_NO_PAD.encode(&self.credential_id),
            "rawId": URL_SAFE_NO_PAD.encode(&self.credential_id),
            "type": "public-key",
            "response": {
                "attestationObject": URL_SAFE_NO_PAD.encode(attestation),
                "clientDataJSON": URL_SAFE_NO_PAD.encode(client_data),
            },
            "clientExtensionResults": {},
        })
    }

    /// Answers `navigator.credentials.get` by signing its challenge.
    fn get(&mut self, options: &Value) -> Value {
        let options = &options["publicKey"];
        let client_data = self.client_data("webauthn.get", &options["challenge"]);
        let auth_data = self.auth_data(options["rpId"].as_str().unwrap(), 0x05);
        let mut signed = auth_data.clone();
        signed.extend(Sha256::digest(&client_data));
        let signature: Signature = self.key.sign(&signed);
        json!({
            "id": URL_SAFE_NO_PAD.encode(&self.credential_id),
            "rawId": URL_SAFE_NO_PAD.encode(&self.credential_id),
            "type": "public-key",
            "response": {
                "authenticatorData": URL_SAFE_NO_PAD.encode(auth_data),
                "clientDataJSON": URL_SAFE_NO_PAD.encode(client_data),
                "signature": URL_SAFE_NO_PAD.encode(signature.to_der().as_bytes()),
                "userHandle": URL_SAFE_NO_PAD.encode(&self.user),
            },
            "clientExtensionResults": {},
        })
    }

    fn client_data(&self, kind: &str, challenge: &Value) -> Vec<u8> {
        serde_json::to_vec(&json!({
            "type": kind,
            "challenge": challenge,
            "origin": self.origin,
            "crossOrigin": false,
        }))
        .unwrap()
    }

    /// The site's hash, flags (user present and verified, plus any given) and the next counter.
    fn auth_data(&mut self, rp_id: &str, flags: u8) -> Vec<u8> {
        if !self.synced {
            self.counter += 1;
        }
        let mut data = Sha256::digest(rp_id.as_bytes()).to_vec();
        data.push(flags);
        data.extend(self.counter.to_be_bytes());
        data
    }
}

fn decode(value: &Value) -> Vec<u8> {
    URL_SAFE_NO_PAD.decode(value.as_str().unwrap()).unwrap()
}

/// A CBOR text string.
fn text(value: &str) -> Vec<u8> {
    let mut out = vec![0x60 | value.len() as u8];
    out.extend(value.as_bytes());
    out
}

/// A CBOR byte string.
fn bytes(value: &[u8]) -> Vec<u8> {
    let mut out = vec![0x59];
    out.extend((value.len() as u16).to_be_bytes());
    out.extend(value);
    out
}

/// A browser: it keeps the cookies the workshop sets, and holds passkeys.
struct Browser {
    app_url: String,
    origin: String,
    cookies: Vec<(String, String)>,
}

impl Browser {
    fn new(app: &App) -> Self {
        Browser {
            app_url: app.url.clone(),
            origin: app.state.public_url.clone(),
            cookies: Vec::new(),
        }
    }

    async fn post(&mut self, path: &str, body: &Value) -> (StatusCode, Value) {
        let cookie = self
            .cookies
            .iter()
            .map(|(name, value)| format!("{name}={value}"))
            .collect::<Vec<_>>()
            .join("; ");
        let response = common::client()
            .post(format!("{}{path}", self.app_url))
            .header("cookie", cookie)
            .json(body)
            .send()
            .await
            .unwrap();
        for set in response.headers().get_all("set-cookie") {
            let (pair, _) = set.to_str().unwrap().split_once(';').unwrap();
            let (name, value) = pair.split_once('=').unwrap();
            self.cookies.retain(|(kept, _)| kept != name);
            if !value.is_empty() {
                self.cookies.push((name.to_string(), value.to_string()));
            }
        }
        let status = response.status();
        (status, response.json().await.unwrap_or(Value::Null))
    }

    fn session(&self) -> Option<String> {
        self.cookies
            .iter()
            .find(|(name, _)| name == "prism3d_session")
            .map(|(name, value)| format!("{name}={value}"))
    }

    /// Enters `code` and `name`, and makes a passkey with `authenticator`.
    async fn join(
        &mut self,
        authenticator: &mut Authenticator,
        code: &str,
        name: &str,
    ) -> StatusCode {
        let (status, options) = self
            .post(
                "/login/passkey/join/options",
                &json!({ "code": code, "name": name }),
            )
            .await;
        if status != StatusCode::OK {
            return status;
        }
        let credential = authenticator.create(&options);
        let body = json!({ "credential": credential, "label": "Laptop" });
        self.post("/login/passkey/join", &body).await.0
    }

    async fn sign_in(&mut self, authenticator: &mut Authenticator) -> StatusCode {
        let (status, options) = self.post("/login/passkey/options", &json!({})).await;
        assert_eq!(status, StatusCode::OK);
        let credential = authenticator.get(&options);
        self.post("/login/passkey", &credential).await.0
    }
}

async fn setup_code(db: &Database) -> String {
    prism3d::setup_code(&db.pool).await.unwrap().unwrap()
}

/// Who the workshop says `session` is, or None when it lets no one in on it.
async fn who(app: &App, session: Option<String>) -> Option<String> {
    let response = common::client()
        .get(format!("{}/api/people", app.url))
        .header("cookie", session.unwrap_or_default())
        .send()
        .await
        .unwrap();
    if response.status() != StatusCode::OK {
        return None;
    }
    let people: Value = response.json().await.unwrap();
    let you = people["you"].as_str()?.to_string();
    people["people"]
        .as_array()?
        .iter()
        .find(|person| person["id"] == you.as_str())
        .and_then(|person| person["name"].as_str())
        .map(str::to_string)
}

async fn require_sign_in(app: &App, session: &str) {
    let changed = common::client()
        .post(format!("{}/api/sign-in-policy", app.url))
        .header("cookie", session)
        .json(&json!({ "required": true }))
        .send()
        .await
        .unwrap();
    assert_eq!(changed.status(), StatusCode::NO_CONTENT);
}

/// Ada joins with the setup code and a passkey, and sign-in is required.
async fn ada_in(db: &Database) -> (App, Authenticator, String) {
    ada_with(db, false).await
}

async fn ada_with(db: &Database, synced: bool) -> (App, Authenticator, String) {
    let app = common::serve(&db.pool).await;
    let code = setup_code(db).await;
    let mut browser = Browser::new(&app);
    let mut passkey = Authenticator::new(&browser.origin);
    passkey.synced = synced;
    assert_eq!(
        browser.join(&mut passkey, &code, "Ada").await,
        StatusCode::NO_CONTENT
    );
    let session = browser.session().expect("a session");
    require_sign_in(&app, &session).await;
    (app, passkey, session)
}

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
    let url = format!("{}/api/session/check?require_profile=true", app.url);
    let check = || {
        common::client()
            .get(&url)
            .header("Cookie", browser.session().expect("passkey session"))
            .send()
    };
    let profile = sqlx::query_scalar::<_, uuid::Uuid>("select id from profiles where name = 'Ada'")
        .fetch_one(&db.pool)
        .await
        .expect("passkey profile");
    let accepted = check().await.expect("session check");
    assert_eq!(accepted.status(), StatusCode::NO_CONTENT);
    assert_eq!(accepted.headers()["X-Prism3D-Profile"], profile.to_string());

    // Check session expiry once the stored credential is gone, independently of the People UI.
    sqlx::query("delete from passkeys where profile_id = $1")
        .bind(profile)
        .execute(&db.pool)
        .await
        .expect("revoke credential");
    let refused = check().await.expect("session check after revocation");
    assert_eq!(refused.status(), StatusCode::UNAUTHORIZED);
    assert!(!refused.headers().contains_key("X-Prism3D-Profile"));
}

#[tokio::test]
async fn the_proxy_does_not_forward_a_project_profile_when_sign_in_is_off() {
    let db = common::database().await;
    let (app, _, session) = ada_in(&db).await;
    sqlx::query("update sign_in_policy set required = false")
        .execute(&db.pool)
        .await
        .expect("turn off sign-in");

    let url = format!("{}/api/session/check?require_profile=true", app.url);
    let response = common::client()
        .get(url)
        .header("Cookie", session)
        .send()
        .await
        .expect("session check");
    // A 401 would lead back to sign-in, which still recognizes the cookie and would return
    // the caller to the same refused Projects route. Projects is unavailable in this mode.
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    assert!(!response.headers().contains_key("X-Prism3D-Profile"));
}

#[tokio::test]
async fn an_open_workshop_still_shows_the_sign_in_page() {
    let db = common::database().await;
    let app = common::serve(&db.pool).await;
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
    let (app, _, _) = ada_in(&db).await;
    sqlx::query(
        "insert into identity_providers (id, name, protocol, issuer_url, client_id, client_secret, enabled) \
         values ($1, 'Workshop', 'oidc', 'https://issuer.example', 'client', 'secret', true)",
    )
    .bind(uuid::Uuid::new_v4())
    .execute(&db.pool)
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
    let app = common::serve(&db.pool).await;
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
    let app = common::serve(&db.pool).await;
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
    let app = common::serve(&db.pool).await;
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
        .fetch_one(&db.pool)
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
        .execute(&db.pool)
        .await
        .unwrap();
    assert_eq!(who(&app, Some(session)).await, None);
}

#[tokio::test]
async fn sign_in_can_be_required_with_passkeys_and_no_provider() {
    let db = common::database().await;
    let (app, _, session) = ada_in(&db).await;
    let providers: i64 = sqlx::query_scalar("select count(*) from identity_providers")
        .fetch_one(&db.pool)
        .await
        .unwrap();
    assert_eq!(providers, 0);
    let anonymous = common::client()
        .get(format!("{}/api/people", app.url))
        .send()
        .await
        .unwrap();
    assert_eq!(anonymous.status(), StatusCode::UNAUTHORIZED);
    assert!(who(&app, Some(session)).await.is_some());
}

#[tokio::test]
async fn with_a_passkey_held_the_last_provider_can_be_turned_off() {
    let db = common::database().await;
    let (app, _, session) = ada_in(&db).await;
    let created = common::client()
        .post(format!("{}/api/identity-providers", app.url))
        .header("cookie", &session)
        .json(&json!({
            "name": "Workshop",
            "protocol": "oidc",
            "issuer_url": "https://issuer.example",
            "client_id": "client",
            "client_secret": "secret"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(created.status(), StatusCode::CREATED);
    let id = created.json::<Value>().await.unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let off = common::client()
        .post(format!("{}/api/identity-providers/{id}", app.url))
        .header("cookie", &session)
        .json(&json!({ "enabled": false }))
        .send()
        .await
        .unwrap();
    assert_eq!(off.status(), StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn at_a_bare_address_there_are_no_passkeys_and_sign_in_stays_off() {
    let db = common::database().await;
    let options = Options {
        bare_address: true,
        ..Options::default()
    };
    let app = common::serve_with(&db.pool, options).await;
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
        .fetch_one(&db.pool)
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
    assert_eq!(invite(grace).await.unwrap().status(), StatusCode::CREATED);
    assert_eq!(
        invite(ada.clone()).await.unwrap().status(),
        StatusCode::CREATED
    );
    let grace_id: String = sqlx::query_scalar("select id::text from profiles where name = 'Grace'")
        .fetch_one(&db.pool)
        .await
        .unwrap();

    let removed = common::client()
        .delete(format!("{}/api/people/{grace_id}", app.url))
        .header("cookie", &ada)
        .send()
        .await
        .unwrap();
    assert_eq!(removed.status(), StatusCode::NO_CONTENT);
    let invites: i64 = sqlx::query_scalar("select count(*) from join_codes where kind = 'invite'")
        .fetch_one(&db.pool)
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
