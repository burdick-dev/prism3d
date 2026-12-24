//! A software passkey and a browser's cookie jar for the passkey tests (ADR 0004): the
//! authenticator makes real P-256 keys and signatures, the way a phone or password manager would.
#![allow(dead_code)]

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use p256::ecdsa::Signature;
use p256::ecdsa::SigningKey;
use p256::ecdsa::signature::Signer;
use reqwest::StatusCode;
use serde_json::Value;
use serde_json::json;
use sha2::Digest;
use sha2::Sha256;

use crate::common;
use crate::common::App;
use crate::common::Database;

/// One passkey, held the way a phone or password manager holds it.
pub struct Authenticator {
    pub key: SigningKey,
    pub credential_id: Vec<u8>,
    pub user: Vec<u8>,
    pub counter: u32,
    /// A synced passkey, such as one in iCloud Keychain, always reports a counter of zero.
    pub synced: bool,
    pub origin: String,
}

impl Authenticator {
    pub fn new(origin: &str) -> Self {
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
    pub fn create(&mut self, options: &Value) -> Value {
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
    pub fn get(&mut self, options: &Value) -> Value {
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

    pub fn client_data(&self, kind: &str, challenge: &Value) -> Vec<u8> {
        serde_json::to_vec(&json!({
            "type": kind,
            "challenge": challenge,
            "origin": self.origin,
            "crossOrigin": false,
        }))
        .unwrap()
    }

    /// The site's hash, flags (user present and verified, plus any given) and the next counter.
    pub fn auth_data(&mut self, rp_id: &str, flags: u8) -> Vec<u8> {
        if !self.synced {
            self.counter += 1;
        }
        let mut data = Sha256::digest(rp_id.as_bytes()).to_vec();
        data.push(flags);
        data.extend(self.counter.to_be_bytes());
        data
    }
}

pub fn decode(value: &Value) -> Vec<u8> {
    URL_SAFE_NO_PAD.decode(value.as_str().unwrap()).unwrap()
}

/// A CBOR text string.
pub fn text(value: &str) -> Vec<u8> {
    let mut out = vec![0x60 | value.len() as u8];
    out.extend(value.as_bytes());
    out
}

/// A CBOR byte string.
pub fn bytes(value: &[u8]) -> Vec<u8> {
    let mut out = vec![0x59];
    out.extend((value.len() as u16).to_be_bytes());
    out.extend(value);
    out
}

/// A browser: it keeps the cookies the workshop sets, and holds passkeys.
pub struct Browser {
    pub app_url: String,
    pub origin: String,
    pub cookies: Vec<(String, String)>,
}

impl Browser {
    pub fn new(app: &App) -> Self {
        Browser {
            app_url: app.url.clone(),
            origin: app.state.public_url.clone(),
            cookies: Vec::new(),
        }
    }

    pub async fn post(&mut self, path: &str, body: &Value) -> (StatusCode, Value) {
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

    pub fn session(&self) -> Option<String> {
        self.cookies
            .iter()
            .find(|(name, _)| name == "prism3d_session")
            .map(|(name, value)| format!("{name}={value}"))
    }

    /// Enters `code` and `name`, and makes a passkey with `authenticator`.
    pub async fn join(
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

    /// Enters a device or recovery code, and makes a passkey with `authenticator` for the profile
    /// the code names.
    pub async fn add(&mut self, authenticator: &mut Authenticator, code: &str) -> StatusCode {
        let (status, options) = self
            .post("/login/passkey/add/options", &json!({ "code": code }))
            .await;
        if status != StatusCode::OK {
            return status;
        }
        let credential = authenticator.create(&options);
        let body = json!({ "credential": credential, "label": "Phone" });
        self.post("/login/passkey/add", &body).await.0
    }

    pub async fn sign_in(&mut self, authenticator: &mut Authenticator) -> StatusCode {
        let (status, options) = self.post("/login/passkey/options", &json!({})).await;
        assert_eq!(status, StatusCode::OK);
        let credential = authenticator.get(&options);
        self.post("/login/passkey", &credential).await.0
    }
}

pub async fn setup_code(db: &Database) -> String {
    prism3d::setup_code(&db.host_store())
        .await
        .unwrap()
        .unwrap()
}

/// Who the workshop says `session` is, or None when it lets no one in on it.
pub async fn who(app: &App, session: Option<String>) -> Option<String> {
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

pub async fn require_sign_in(app: &App, session: &str) {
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
pub async fn ada_in(db: &Database) -> (App, Authenticator, String) {
    ada_with(db, false).await
}

pub async fn ada_with(db: &Database, synced: bool) -> (App, Authenticator, String) {
    let app = common::serve(db).await;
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

/// A signed-in request to the workshop's API: `method` on `path`, with `body` when there is one.
pub async fn call(
    app: &App,
    session: &str,
    method: reqwest::Method,
    path: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut request = common::client()
        .request(method, format!("{}{path}", app.url))
        .header("cookie", session);
    if let Some(body) = body {
        request = request.json(&body);
    }
    let response = request.send().await.unwrap();
    let status = response.status();
    (status, response.json().await.unwrap_or(Value::Null))
}

/// Ada invites Grace, who joins with a passkey. Grace's session, key and profile id.
pub async fn grace_joins(app: &App, ada: &str) -> (String, Authenticator, String) {
    let (_, invite) = call(app, ada, reqwest::Method::POST, "/api/people/invites", None).await;
    let mut browser = Browser::new(app);
    let mut key = Authenticator::new(&browser.origin);
    let code = invite["code"].as_str().unwrap();
    assert_eq!(
        browser.join(&mut key, code, "Grace").await,
        StatusCode::NO_CONTENT
    );
    let session = browser.session().expect("a session");
    let (_, people) = call(app, &session, reqwest::Method::GET, "/api/people", None).await;
    let id = people["you"].as_str().unwrap().to_string();
    (session, key, id)
}
