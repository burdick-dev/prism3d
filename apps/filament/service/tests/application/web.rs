//! The filament app's build, served at /filament. No database is needed to serve it.

use std::path::Path;
use std::path::PathBuf;

use filament::catalog::Catalog;
use filament_service::Database;
use sqlx::PgPool;

/// The page of the build, marked for the bundled host as Vite writes it.
pub(super) const INDEX: &str = r#"<!doctype html><html data-filament-host="bundled"><title>Filament · Prism3D</title><div id="root"></div></html>"#;

/// A build as Vite writes it: the page, and its hashed assets.
pub(super) fn build() -> PathBuf {
    let root = std::env::temp_dir().join(format!("filament-web-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(root.join("assets")).expect("assets");
    std::fs::write(root.join("index.html"), INDEX).expect("page");
    std::fs::write(root.join("assets/app-1a2b.js"), "console.log('filament')").expect("script");
    root
}

async fn serve(web_root: &Path) -> String {
    let pool = PgPool::connect_lazy("postgres://unused@127.0.0.1/unused").expect("lazy pool");
    let router = filament_service::router(
        Database::Postgres(pool),
        Catalog::default(),
        web_root,
        "https://prism3d.example",
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let address = listener.local_addr().expect("address").to_string();
    tokio::spawn(filament_service::serve(listener, router));
    address
}

async fn get(address: &str, path: &str) -> (u16, String, String) {
    let response = reqwest::get(format!("http://{address}{path}"))
        .await
        .expect("request");
    let status = response.status().as_u16();
    let kind = response
        .headers()
        .get("content-type")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string();
    // The media type alone, without its parameters such as the character set.
    let kind = kind
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_string();
    (status, kind, response.text().await.expect("body"))
}

#[tokio::test]
async fn every_page_of_the_app_is_its_index_and_assets_are_files() {
    let root = build();
    let address = serve(&root).await;
    for page in [
        "/filament",
        "/filament/",
        "/filament/catalog",
        "/filament/catalog/bambu-pla-basic",
    ] {
        let (status, kind, body) = get(&address, page).await;
        assert_eq!(status, 200, "{page}");
        assert_eq!(kind, "text/html", "{page}");
        assert_eq!(body, INDEX, "{page}");
    }
    let (status, kind, body) = get(&address, "/filament/assets/app-1a2b.js").await;
    assert_eq!((status, body.as_str()), (200, "console.log('filament')"));
    assert_eq!(kind, "text/javascript");

    // A missing asset is not the page, so a stale tab fails loudly instead of running HTML.
    assert_eq!(get(&address, "/filament/assets/gone.js").await.0, 404);
    // Nothing outside /filament is served from the build.
    assert_eq!(get(&address, "/index.html").await.0, 404);
    assert_eq!(get(&address, "/settings").await.0, 404);
    assert_eq!(get(&address, "/login").await.0, 404);
    std::fs::remove_dir_all(root).expect("clean up");
}

#[tokio::test]
async fn without_a_build_the_app_is_not_found_and_the_api_still_answers() {
    let address = serve(Path::new("/nonexistent/web")).await;
    assert_eq!(get(&address, "/filament").await.0, 404);
    assert_eq!(get(&address, "/filament/catalog").await.0, 404);
    let (status, _, body) = get(&address, "/api/filament/health").await;
    assert_eq!((status, body.as_str()), (200, "ok"));
}

// After an upgrade the old page would name assets that are gone, so the page is always revalidated.
#[tokio::test]
async fn the_page_is_revalidated_before_a_browser_reuses_it() {
    let root = build();
    let address = serve(&root).await;
    for page in ["/filament", "/filament/catalog/bambu-pla-basic"] {
        let response = reqwest::get(format!("http://{address}{page}"))
            .await
            .expect("request");
        assert_eq!(
            response
                .headers()
                .get("cache-control")
                .map(|value| value.to_str().unwrap()),
            Some("no-cache"),
            "{page}"
        );
    }
    std::fs::remove_dir_all(root).expect("clean up");
}
