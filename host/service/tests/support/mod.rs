mod database;

use std::sync::Arc;

use axum::http::{HeaderMap, header};
use prism3d_host::{HostPool, LocalConfig};
use prism3d_identity::cookie::{SessionKey, Way, way_cookie};
use prism3d_identity::cookie_headers::SESSION_COOKIE;
use uuid::Uuid;

pub(crate) use database::fixture_query;
pub use database::{close, database};

const SESSION_KEY: SessionKey = [17; 32];
pub const PROFILE: Uuid = Uuid::from_u128(1);
pub const PASSKEY: Uuid = Uuid::from_u128(2);
pub const VERSION: i64 = 1;

pub fn config() -> LocalConfig {
    LocalConfig {
        session_key: SESSION_KEY,
        providers: Vec::new(),
        settings_key: None,
        replace_settings_key: false,
    }
}

pub async fn host(pool: &HostPool) -> prism3d_identity::Host {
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

pub async fn member(pool: &HostPool, machines: &[Uuid]) {
    let statement = "insert into profiles (id, name, access_version, printer_ids) \
                     values ($1, 'Fixture', $2, $3)";
    match pool {
        HostPool::Postgres(pool) => sqlx::query(statement)
            .bind(PROFILE)
            .bind(VERSION)
            .bind(machines)
            .execute(pool)
            .await
            .map(drop),
        HostPool::Sqlite(pool) => sqlx::query(statement)
            .bind(PROFILE)
            .bind(VERSION)
            .bind(sqlx::types::Json(machines))
            .execute(pool)
            .await
            .map(drop),
    }
    .expect("add fixture Member with scoped grant");
    // Session checks only need the passkey's row, not a WebAuthn ceremony.
    fixture_query!(
        execute,
        pool,
        "insert into passkeys (id, profile_id, credential_id, credential, label)
         values ($1, $2, $3, '{}', 'Fixture')",
        PASSKEY,
        PROFILE,
        &[1_u8][..],
    )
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
