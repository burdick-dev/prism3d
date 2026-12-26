//! The request is independent of the installation. Never follow a feed-provided URL.

use std::time::Duration;

use reqwest::{Client, StatusCode, redirect};

use super::inventory;
use crate::Product;

const PUBLIC_RELEASES: &str =
    "https://api.github.com/repos/prism3d-app/prism3d/releases?per_page=100";
// Allow a page of release bodies and asset metadata but never an unbounded response.
const MAX_BYTES: usize = 8 * 1024 * 1024;
// This is a manual button action; do not leave it waiting for an offline host.
const TIMEOUT: Duration = Duration::from_secs(12);

#[derive(Clone)]
pub(super) enum Source {
    GitHub,
    #[cfg(test)]
    Loopback(String),
}

#[derive(Debug, thiserror::Error)]
pub(super) enum Failure {
    #[error("release list unavailable")]
    Http(#[from] reqwest::Error),
    #[error("unexpected release list status: {0}")]
    Status(StatusCode),
    #[error("release list too large")]
    TooLarge,
    #[error("unverified release inventory")]
    Inventory(#[from] inventory::Invalid),
}

impl Source {
    fn endpoint(&self) -> &str {
        match self {
            Self::GitHub => PUBLIC_RELEASES,
            #[cfg(test)]
            Self::Loopback(url) => url,
        }
    }

    pub(super) async fn check(
        &self,
        product: Product,
        installed: &str,
    ) -> Result<Option<inventory::Update>, Failure> {
        // A dedicated client cannot inherit application cookies, proxy credentials,
        // authorization, identifiers or version-specific user agents.
        let mut response = Client::builder()
            .no_proxy()
            .timeout(TIMEOUT)
            .redirect(redirect::Policy::none())
            .retry(reqwest::retry::never())
            .user_agent("Prism3D")
            .build()?
            .get(self.endpoint())
            .header("Accept", "application/vnd.github+json")
            .header("Cache-Control", "no-cache")
            .send()
            .await?;
        if response.status() != StatusCode::OK {
            return Err(Failure::Status(response.status()));
        }
        let mut body = Vec::new();
        while let Some(bytes) = response.chunk().await? {
            if bytes.len() > MAX_BYTES - body.len() {
                return Err(Failure::TooLarge);
            }
            body.extend_from_slice(&bytes);
        }
        Ok(inventory::compare(&body, product, installed)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn production_uses_a_fixed_public_resource() {
        assert_eq!(
            Source::GitHub.endpoint(),
            "https://api.github.com/repos/prism3d-app/prism3d/releases?per_page=100"
        );
    }

    #[tokio::test]
    async fn an_unreachable_host_is_not_a_successful_check() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let source = Source::Loopback(format!("http://{}", listener.local_addr().unwrap()));
        drop(listener);
        assert!(matches!(
            source.check(Product::Prism3D, "2026.12.0-alpha.1").await,
            Err(Failure::Http(_))
        ));
    }
}
