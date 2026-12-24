//! Disposable browser fixture for the standalone Projects document.
//! The production standalone identity deployment is owned by #500.

use axum::{Router, response::Redirect, routing::get};
use prism3d_host::{BundleConfig, settings_document, web_root};
use prism3d_identity::sign_in;
use sqlx::PgPool;
use tokio::net::TcpListener;
use tower_http::services::ServeFile;

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let config = BundleConfig::from_env().expect("disposable host configuration");
    let pool = PgPool::connect(&config.database_url)
        .await
        .expect("disposable identity database");
    prism3d_host::migrate(&pool)
        .await
        .expect("migrate the Host database");
    let setup = config
        .identity
        .prepare(&pool)
        .await
        .expect("initialize the identity store")
        .expect("the fixture uses a fresh identity database");
    eprintln!("Setup code: {setup}");
    let root = web_root();
    let index = ServeFile::new(root.join("index.html"));
    let host = config
        .identity
        .into_host(pool, &root, "index.html")
        .expect("serve the disposable host");
    let router = Router::new()
        .route("/health", get(|| async { "ok" }))
        .route("/", get(|| async { Redirect::to("/library") }))
        .route_service("/_prism3d/release/projects", index)
        .merge(settings_document(host.clone()))
        .merge(sign_in::routes(host));
    let listener = TcpListener::bind(config.bind)
        .await
        .expect("fixture listener");
    axum::serve(listener, router).await.expect("fixture server");
}
