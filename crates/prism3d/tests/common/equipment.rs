//! Equipment integration fixtures act as a signed-in Admin. Tests of
//! anonymous access use `anonymous::serve` without a default cookie.
pub use super::*;

pub async fn serve(db: &Database) -> App {
    serve_with(db, Options::default()).await
}

pub async fn serve_with_database() -> (Database, App) {
    let db = database().await;
    let app = serve(&db).await;
    (db, app)
}

pub async fn serve_with(db: &Database, mut options: Options) -> App {
    let provider = test_provider();
    let cookie = admin_cookie(&db.host_pool, provider.id).await;
    options.providers.push(provider);
    serve_with_cookie(db, options, Some(cookie)).await
}
