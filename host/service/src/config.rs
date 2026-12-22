//! Read the existing bundle deployment settings before startup. This is not
//! the configuration interface between apps.

use std::env;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use prism3d_ai::SettingsKey;
use prism3d_identity::cookie::{SessionKey, decode_key};
use prism3d_identity::{
    Host, Product, Provider, Secrets, public_origin, read_providers_file, sign_in,
};
use sqlx::PgPool;

/// Deployment inputs for the existing bundle listener and shared database.
pub struct BundleConfig {
    pub database_url: String,
    pub bind: SocketAddr,
    pub settings_key: Option<SettingsKey>,
    pub identity: BundleIdentity,
}

impl BundleConfig {
    /// Read the bundle's environment before starting any services.
    ///
    /// # Errors
    /// Returns a startup diagnostic if a required setting is absent or invalid.
    pub fn from_env() -> Result<Self, String> {
        let database_url = env::var("DATABASE_URL").map_err(|_| "DATABASE_URL is required")?;
        let session_key = env::var("PRISM3D_SESSION_KEY")
            .ok()
            .as_deref()
            .and_then(decode_key)
            .ok_or("PRISM3D_SESSION_KEY must be base64 for at least 32 bytes")?;
        let public_url = env::var("PRISM3D_PUBLIC_URL")
            .ok()
            .and_then(|url| public_origin(&url))
            .ok_or("PRISM3D_PUBLIC_URL must be an https origin, or http on localhost")?;
        let bind = match env::var("PRISM3D_BIND") {
            Ok(value) => value
                .parse::<SocketAddr>()
                .map_err(|_| "PRISM3D_BIND must be an ip:port address")?,
            Err(_) => SocketAddr::from(([0, 0, 0, 0], 8080)),
        };
        // The identity providers the deployment lists, or none without a file (ADR 0004).
        let providers = read_providers_file(
            env::var("PRISM3D_PROVIDERS_FILE").ok().as_deref(),
            &Secrets::deployment(),
        )?;
        let settings_key = SettingsKey::configured(env::var("PRISM3D_SETTINGS_KEY_FILE"))?;
        Ok(Self {
            database_url,
            bind,
            settings_key,
            identity: BundleIdentity {
                session_key,
                public_url,
                providers,
            },
        })
    }
}

/// Sign-in settings validated before the release connects to the database.
pub struct BundleIdentity {
    session_key: SessionKey,
    public_url: String,
    providers: Vec<Provider>,
}

impl BundleIdentity {
    /// Prepare the existing identity store and return a setup code if needed.
    ///
    /// # Errors
    /// Returns the database error if sign-in cannot be prepared.
    pub async fn prepare(&self, pool: &PgPool) -> Result<Option<String>, sqlx::Error> {
        sign_in::prepare(pool, &self.providers).await
    }

    /// Build the shared sign-in Host on the pool the release already migrated.
    ///
    /// # Errors
    /// Returns a startup diagnostic if the HTTP client cannot be built.
    pub fn into_host(self, pool: PgPool, web_root: &Path) -> Result<Host, String> {
        Ok(Host {
            product: Product::Prism3D,
            pool,
            session_key: Arc::new(self.session_key),
            public_url: self.public_url,
            providers: Arc::new(self.providers),
            http: reqwest::Client::builder()
                .timeout(Duration::from_secs(10))
                .build()
                .map_err(|error| format!("http client failed: {error}"))?,
            web_index: std::fs::read_to_string(web_root.join("index.html"))
                .ok()
                .map(Into::into),
        })
    }
}

/// Resolve the web build directory for the bundle.
pub fn web_root() -> PathBuf {
    resolve_web_root(
        env::var("PRISM3D_WEB_ROOT").ok().as_deref(),
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/dist"),
    )
}

fn resolve_web_root(configured: Option<&str>, compiled: &Path) -> PathBuf {
    if let Some(root) = configured.map(str::trim).filter(|root| !root.is_empty()) {
        return PathBuf::from(root);
    }
    if compiled.join("index.html").is_file() {
        return compiled.to_path_buf();
    }
    PathBuf::from("web/dist")
}

#[cfg(test)]
mod tests {
    #[test]
    fn web_root_uses_the_configured_directory_before_the_compiled_one() {
        let compiled = std::env::temp_dir().join("prism3d-web-root-test");
        let _ = std::fs::remove_dir_all(&compiled);
        std::fs::create_dir_all(&compiled).expect("temp web root");
        std::fs::write(compiled.join("index.html"), "<div id=\"root\"></div>").expect("index");
        assert_eq!(
            super::resolve_web_root(Some("/app/web/dist"), &compiled),
            std::path::PathBuf::from("/app/web/dist")
        );
        assert_eq!(super::resolve_web_root(Some("  "), &compiled), compiled);
        assert_eq!(
            super::resolve_web_root(None, std::path::Path::new("/missing/web/dist")),
            std::path::PathBuf::from("web/dist")
        );
        let _ = std::fs::remove_dir_all(&compiled);
    }
}
