//! Read the existing bundle deployment settings before startup. This is not
//! the configuration interface between apps.

use std::env;
use std::net::{AddrParseError, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use prism3d_ai::SettingsKey;
use prism3d_identity::cookie::{SessionKey, decode_key};
use prism3d_identity::{
    Host, Product, Provider, Secrets, public_origin, read_providers_file, sign_in,
};
use sqlx::PgPool;

use crate::release::WorkshopProfile;

/// Why the bundle could not configure or prepare its sign-in Host.
#[derive(Debug, thiserror::Error)]
pub enum StartupError {
    #[error("DATABASE_URL is required")]
    DatabaseUrl,
    // Keep the existing diagnostic without retaining the non-Unicode URL or its credentials.
    #[error("DATABASE_URL is required")]
    DatabaseUrlEncoding,
    #[error("PRISM3D_SESSION_KEY must be base64 for at least 32 bytes")]
    SessionKey,
    #[error("PRISM3D_PUBLIC_URL must be an https origin, or http on localhost")]
    PublicUrl,
    #[error("PRISM3D_BIND must be an ip:port address")]
    Bind(#[from] AddrParseError),
    // These existing readers supply a deployment diagnostic rather than a typed cause.
    #[error("{0}")]
    ProvidersFile(String),
    #[error("{0}")]
    SettingsKeyFile(String),
    #[error("sign-in startup failed: {0}")]
    PrepareIdentity(#[from] sqlx::Error),
    #[error("http client failed: {0}")]
    HttpClient(#[from] reqwest::Error),
}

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
    pub fn from_env() -> Result<Self, StartupError> {
        Self::read(|name| env::var(name))
    }

    fn read(lookup: impl Fn(&str) -> Result<String, env::VarError>) -> Result<Self, StartupError> {
        let database_url = lookup("DATABASE_URL").map_err(|error| match error {
            env::VarError::NotPresent => StartupError::DatabaseUrl,
            env::VarError::NotUnicode(_) => StartupError::DatabaseUrlEncoding,
        })?;
        let session_key = lookup("PRISM3D_SESSION_KEY")
            .ok()
            .as_deref()
            .and_then(decode_key)
            .ok_or(StartupError::SessionKey)?;
        let public_url = lookup("PRISM3D_PUBLIC_URL")
            .ok()
            .and_then(|url| public_origin(&url))
            .ok_or(StartupError::PublicUrl)?;
        let bind = match lookup("PRISM3D_BIND") {
            Ok(value) => value.parse()?,
            Err(_) => SocketAddr::from(([0, 0, 0, 0], 8080)),
        };
        // The identity providers the deployment lists, or none without a file (ADR 0004).
        let providers = read_providers_file(
            lookup("PRISM3D_PROVIDERS_FILE").ok().as_deref(),
            &Secrets::deployment(),
        )
        .map_err(StartupError::ProvidersFile)?;
        let settings_key = SettingsKey::configured(lookup("PRISM3D_SETTINGS_KEY_FILE"))
            .map_err(StartupError::SettingsKeyFile)?;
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
    pub async fn prepare(&self, pool: &PgPool) -> Result<Option<String>, StartupError> {
        Ok(sign_in::prepare(pool, &self.providers).await?)
    }

    /// Build the shared sign-in Host on the pool the release already migrated.
    ///
    /// # Errors
    /// Returns a startup diagnostic if the HTTP client cannot be built.
    pub fn into_host(self, pool: PgPool, web_root: &Path) -> Result<Host, StartupError> {
        Ok(Host {
            product: Product::Prism3D,
            pool,
            session_key: Arc::new(self.session_key),
            public_url: self.public_url,
            providers: Arc::new(self.providers),
            http: reqwest::Client::builder()
                .timeout(Duration::from_secs(10))
                .build()?,
            web_index: std::fs::read_to_string(
                web_root.join(WorkshopProfile::configured().document()),
            )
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
    use std::env::VarError;
    use std::error::Error;
    use std::net::SocketAddr;

    use super::{BundleConfig, StartupError};

    fn deployment(name: &str) -> Result<String, VarError> {
        match name {
            "DATABASE_URL" => Ok("postgres://localhost/workshop".into()),
            "PRISM3D_SESSION_KEY" => Ok("AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=".into()),
            "PRISM3D_PUBLIC_URL" => Ok("http://localhost".into()),
            _ => Err(VarError::NotPresent),
        }
    }

    #[test]
    fn the_deployment_defaults_to_port_8080_but_refuses_an_invalid_bind_address() {
        let config = BundleConfig::read(deployment).expect("only required values are set");
        assert_eq!(config.bind, SocketAddr::from(([0, 0, 0, 0], 8080)));
        let invalid_bind = |name: &str| match name {
            "PRISM3D_BIND" => Ok("invalid".into()),
            _ => deployment(name),
        };
        let Some(error @ StartupError::Bind(_)) = BundleConfig::read(invalid_bind).err() else {
            panic!("an invalid address must be a bind error");
        };
        assert!(
            error
                .source()
                .is_some_and(|cause| cause.is::<std::net::AddrParseError>())
        );
    }

    #[test]
    fn missing_required_values_are_reported_before_connecting() {
        let without = |missing| {
            BundleConfig::read(|name| match name == missing {
                true => Err(VarError::NotPresent),
                false => deployment(name),
            })
        };
        assert!(matches!(
            without("DATABASE_URL"),
            Err(StartupError::DatabaseUrl)
        ));
        assert!(matches!(
            without("PRISM3D_SESSION_KEY"),
            Err(StartupError::SessionKey)
        ));
        assert!(matches!(
            without("PRISM3D_PUBLIC_URL"),
            Err(StartupError::PublicUrl)
        ));
    }

    #[test]
    fn an_invalid_database_url_encoding_is_distinguished_from_an_absent_url() {
        let settings = |name: &str| match name {
            "DATABASE_URL" => Err(VarError::NotUnicode("fixture".into())),
            _ => deployment(name),
        };
        assert!(matches!(
            BundleConfig::read(settings),
            Err(StartupError::DatabaseUrlEncoding)
        ));
    }

    #[test]
    fn an_unreadable_named_file_identifies_the_setting_it_configures() {
        let using_directory = |specified| {
            BundleConfig::read(|name| match name == specified {
                true => Ok(".".into()),
                false => deployment(name),
            })
        };
        assert!(matches!(
            using_directory("PRISM3D_PROVIDERS_FILE"),
            Err(StartupError::ProvidersFile(_))
        ));
        assert!(matches!(
            using_directory("PRISM3D_SETTINGS_KEY_FILE"),
            Err(StartupError::SettingsKeyFile(_))
        ));
    }

    #[tokio::test]
    async fn the_identity_host_uses_the_packaged_release_without_requiring_a_database_connection() {
        let root = tempfile::tempdir().expect("web root");
        let config = BundleConfig::read(deployment).expect("local deployment");
        let pool = sqlx::postgres::PgPoolOptions::new()
            .connect_lazy(&config.database_url)
            .expect("identity database address");
        let index = "<!doctype html><title>Release</title>";
        tokio::try_join!(
            tokio::fs::write(root.path().join("index.html"), index),
            tokio::fs::write(root.path().join("without-projects.html"), index),
        )
        .expect("packaged release entries");
        let host = config
            .identity
            .into_host(pool, root.path())
            .expect("identity host");
        assert_eq!(host.web_index.as_deref(), Some(index));
    }

    #[test]
    fn web_root_uses_the_configured_directory_before_the_compiled_one() {
        let compiled =
            std::env::temp_dir().join(format!("prism3d-web-root-test-{}", std::process::id()));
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
