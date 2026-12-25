//! Standalone private API requests authenticate with a cookie, never proxy identity headers.

use super::Service;
use prism3d_identity::cookie::{SessionKey, Way, way_cookie};
use prism3d_identity::cookie_headers::SESSION_COOKIE;
use reqwest::{Client, header};
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

pub struct Person {
    pub id: Uuid,
    pub passkey: Uuid,
    key: SessionKey,
}

impl Person {
    async fn seed(pool: &PgPool, key: SessionKey, name: &str, role: &str) -> Self {
        let id = Uuid::new_v4();
        sqlx::query("insert into profiles(id,name,workshop_role) values($1,$2,$3)")
            .bind(id)
            .bind(name)
            .bind(role)
            .execute(pool)
            .await
            .expect("local profile");
        Self::device(pool, key, id).await
    }

    async fn device(pool: &PgPool, key: SessionKey, id: Uuid) -> Self {
        let passkey = Uuid::new_v4();
        // A session checks the exact credential ID, not a new WebAuthn assertion.
        sqlx::query(
            "insert into passkeys(id,profile_id,credential_id,credential,label)
             values($1,$2,uuid_send($1),'{}','Device')",
        )
        .bind(passkey)
        .bind(id)
        .execute(pool)
        .await
        .expect("local passkey");
        Self { id, passkey, key }
    }

    pub async fn another_device(&self, pool: &PgPool) -> Self {
        Self::device(pool, self.key, self.id).await
    }

    pub fn cookie(&self, version: i64) -> String {
        let value = way_cookie(&self.key, Way::Passkey(self.passkey), self.id, version);
        format!("{SESSION_COOKIE}={value}")
    }

    pub fn client(&self, version: i64) -> Client {
        let mut headers = header::HeaderMap::new();
        headers.insert(header::COOKIE, self.cookie(version).parse().unwrap());
        Client::builder().default_headers(headers).build().unwrap()
    }
}

/// The usual Admin client on `Service`, plus a second person for grant and session tests.
pub async fn with_member() -> (Service, Person) {
    with_tailscale(filament_service::DEFAULT_TAILSCALE_API).await
}

pub async fn with_tailscale(api: &str) -> (Service, Person) {
    with_settings(api, None).await
}

pub async fn with_settings(
    api: &str,
    settings_key: Option<prism3d_ai::SettingsKey>,
) -> (Service, Person) {
    let (database, host) = tokio::join!(super::OwnerDatabase::fresh(), async {
        // The standalone case opens a raw Host itself, then starts local identity.
        // Clone only the SQL baseline, never a session key, profile or device.
        if std::env::var_os("P790_CLONE").is_some() {
            test_support::host_database().await
        } else {
            test_support::postgres().await
        }
    });
    let mut settings = super::settings(&database, test_support::catalog().to_path_buf());
    settings.mode = filament_service::Mode::Standalone;
    settings.tailscale_api = api.to_string();
    let mut key = [0; 32];
    getrandom::fill(&mut key).expect("disposable session key");
    let local = filament_service::LocalConfig {
        session_key: key,
        providers: vec![],
        settings_key,
        replace_settings_key: false,
    };
    let server = filament_service::start_standalone(&settings, &host.url, local)
        .await
        .expect("start standalone");
    let admin = Person::seed(&host.pool, key, "Ada", "admin").await;
    let member = Person::seed(&host.pool, key, "Grace", "member").await;
    (
        super::serving(database, host, None, server, admin.client(0)),
        member,
    )
}

pub async fn set_required(service: &Service, required: bool) {
    let (status, body) = service
        .post("/api/sign-in-policy", json!({ "required": required }))
        .await;
    assert_eq!(status, 204, "{body}");
}

/// Public API clients can only be registered and used with sign-in required.
pub async fn required() -> Service {
    let service = super::standalone().await;
    set_required(&service, true).await;
    service
}
