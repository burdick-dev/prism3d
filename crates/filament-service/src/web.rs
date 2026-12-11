//! The filament app's build, served at `/filament` on the workshop's origin (ADR 0008).
//!
//! The app routes in the browser, so every page under `/filament` answers with its `index.html`.
//! Only `/filament/assets/` is files, and a missing asset is a 404 rather than the page. Without a
//! build there is no page, and `/filament` answers 404 while the API still works.

use std::path::Path;

use axum::Router;
use axum::routing::get_service;
use tower_http::services::ServeDir;
use tower_http::services::ServeFile;

use crate::AppState;

pub fn routes(root: &Path) -> Router<AppState> {
    let page = get_service(ServeFile::new(root.join("index.html")));
    Router::new()
        .nest_service("/filament/assets", ServeDir::new(root.join("assets")))
        .route_service("/filament", page.clone())
        .route_service("/filament/", page.clone())
        .route_service("/filament/{*page}", page)
}
