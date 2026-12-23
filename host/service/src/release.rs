//! App routes are still admitted by the existing owner and proxy.
//! These endpoints only provide release HTML after that routing has succeeded.

use std::path::Path;

use axum::Router;
use axum::http::{HeaderName, HeaderValue};
use tower_http::services::ServeFile;
use tower_http::set_header::SetResponseHeaderLayer;

#[derive(Clone, Copy)]
pub(super) enum WorkshopProfile {
    Full,
    WithoutProjects,
}

/// Select the app's release document using the same deployment profile as the Host shell.
pub fn workshop_document() -> &'static str {
    WorkshopProfile::configured().document()
}

impl WorkshopProfile {
    pub(super) fn configured() -> Self {
        Self::from_projects_profile(std::env::var("PROJECTS_PROFILE").ok().as_deref())
    }

    fn from_projects_profile(value: Option<&str>) -> Self {
        match value {
            Some("without_projects") => Self::WithoutProjects,
            _ => Self::Full,
        }
    }

    pub(super) fn document(self) -> &'static str {
        match self {
            Self::Full => "index.html",
            Self::WithoutProjects => "without-projects.html",
        }
    }

    pub(super) fn pages<S>(self, root: &Path) -> Router<S>
    where
        S: Clone + Send + Sync + 'static,
    {
        let routes = match self {
            Self::Full => Router::new().route_service(
                "/_prism3d/release/projects",
                ServeFile::new(root.join("projects/index.html")),
            ),
            Self::WithoutProjects => Router::new(),
        };
        routes.layer(SetResponseHeaderLayer::overriding(
            HeaderName::from_static("x-prism3d-document"),
            HeaderValue::from_static("host"),
        ))
    }
}

#[cfg(test)]
mod tests;
