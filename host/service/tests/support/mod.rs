use std::sync::Arc;

use axum::http::{HeaderMap, header};
use prism3d_host::LocalConfig;
use prism3d_identity::cookie::{SessionKey, Way, way_cookie};
use prism3d_identity::cookie_headers::SESSION_COOKIE;
use sqlx::PgPool;
use test_support::Postgres;
use uuid::Uuid;

const SESSION_KEY: SessionKey = [17; 32];
pub const PROFILE: Uuid = Uuid::from_u128(1);
pub const PASSKEY: Uuid = Uuid::from_u128(2);
pub const VERSION: i64 = 1;

pub async fn database() -> Postgres {
    let database = test_support::postgres().await;
    // The release supplies these migrations; the Host needs no app tables.
    sqlx::raw_sql(concat!(
        include_str!(
            "../../../../crates/filament-service/migrations/standalone/0033_local_identity.sql"
        ),
        include_str!("../../../../crates/filament-service/migrations/standalone/0034_local_ai.sql"),
        include_str!(
            "../../../../crates/filament-service/migrations/standalone/0036_home_assistant.sql"
        ),
    ))
    .execute(&database.pool)
    .await
    .expect("migrate the Host schema on disposable Postgres");
    database
}

pub fn config() -> LocalConfig {
    LocalConfig {
        session_key: SESSION_KEY,
        providers: Vec::new(),
        settings_key: None,
        replace_settings_key: false,
    }
}

pub async fn host(pool: &PgPool) -> prism3d_identity::Host {
    prism3d_host::prepare_local(
        config(),
        pool.clone(),
        prism3d_identity::Product::Prism3D,
        "http://localhost".into(),
        Some(Arc::from("<!DOCTYPE html><title>Host fixture</title>")),
    )
    .await
    .expect("prepare Host")
    .identity
}

pub async fn member(pool: &PgPool, machines: &[Uuid]) {
    sqlx::query("insert into profiles (id, name, access_version, printer_ids) values ($1, 'Fixture', $2, $3)")
        .bind(PROFILE)
        .bind(VERSION)
        .bind(machines)
        .execute(pool)
        .await
        .expect("add fixture Member with scoped grant");
    // Session checks only need the passkey's row, not a WebAuthn ceremony.
    sqlx::query("insert into passkeys (id, profile_id, credential_id, credential, label) values ($1, $2, '\\x01', '{}', 'Fixture')")
        .bind(PASSKEY)
        .bind(PROFILE)
        .execute(pool)
        .await
        .expect("add fixture passkey");
}

pub fn session_headers(way: Way, version: i64) -> HeaderMap {
    let cookie = way_cookie(&SESSION_KEY, way, PROFILE, version);
    let mut headers = HeaderMap::new();
    headers.insert(
        header::COOKIE,
        format!("{SESSION_COOKIE}={cookie}")
            .parse()
            .expect("cookie"),
    );
    headers
}
