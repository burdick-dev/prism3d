//! Equipment integration fixtures act as a signed-in Admin. Tests of
//! anonymous access use `anonymous::serve` without a default cookie.
#![allow(dead_code)]

#[path = "mod.rs"]
pub mod anonymous;
pub use anonymous::*;

pub async fn serve(pool: &sqlx::PgPool) -> App {
    serve_with(pool, Options::default()).await
}

pub async fn serve_with_database() -> (Database, App) {
    let db = database().await;
    let app = serve(&db.pool).await;
    (db, app)
}

pub async fn serve_with(pool: &sqlx::PgPool, mut options: Options) -> App {
    let provider = test_provider();
    let cookie = admin_cookie(pool, provider.id).await;
    options.providers.push(provider);
    serve_with_cookie(pool, options, Some(cookie)).await
}
