//! Read local Host deployment settings before startup. This is not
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

/// Why a deployment could not configure or prepare its local Host.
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
    #[error("settings key check failed: {0}")]
    CheckSettingsKey(#[source] sqlx::Error),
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
        let session_key = session_key(lookup("PRISM3D_SESSION_KEY").ok().as_deref())?;
        let public_url = lookup("PRISM3D_PUBLIC_URL")
            .ok()
            .and_then(|url| public_origin(&url))
            .ok_or(StartupError::PublicUrl)?;
        let bind = match lookup("PRISM3D_BIND") {
            Ok(value) => value.parse()?,
            Err(_) => SocketAddr::from(([0, 0, 0, 0], 8080)),
        };
        // The identity providers the deployment lists, or none without a file (ADR 0004).
        let providers = providers(
            lookup("PRISM3D_PROVIDERS_FILE").ok().as_deref(),
            &Secrets::deployment(),
        )?;
        let settings_key = SettingsKey::configured(lookup("PRISM3D_SETTINGS_KEY_FILE"))
            .map_err(StartupError::SettingsKeyFile)?;
        Ok(Self {
            database_url,
            bind,
            settings_key,
            identity: BundleIdentity {
                sign_in: LocalSignIn {
                    session_key,
                    providers,
                },
                public_url,
            },
        })
    }
}

/// Sign-in settings validated before the release connects to the database.
pub struct BundleIdentity {
    sign_in: LocalSignIn,
    public_url: String,
}

impl BundleIdentity {
    /// Prepare the existing identity store and return a setup code if needed.
    ///
    /// # Errors
    /// Returns the database error if sign-in cannot be prepared.
    pub async fn prepare(&self, pool: &PgPool) -> Result<Option<String>, StartupError> {
        self.sign_in.prepare(pool).await
    }

    /// Build the shared sign-in Host on the pool the release already migrated.
    ///
    /// # Errors
    /// Returns a startup diagnostic if the HTTP client cannot be built.
    pub fn into_host(
        self,
        pool: PgPool,
        web_root: &Path,
        document: &str,
    ) -> Result<Host, StartupError> {
        let http = http_client()?;
        let entry = web_root.join(document);
        let web_index = std::fs::read_to_string(entry).ok().map(Into::into);
        Ok(self
            .sign_in
            .into_host(pool, Product::Prism3D, self.public_url, web_index, http))
    }
}

/// Credentials for a local Host, read before opening the release's database.
pub struct LocalConfig {
    /// Key with which this installation opens its own session cookies.
    pub session_key: SessionKey,
    /// Sign-in providers this installation enables.
    pub providers: Vec<Provider>,
    /// Optional key with which Host settings keep provider credentials.
    pub settings_key: Option<SettingsKey>,
    /// Whether this start may replace a lost settings key.
    pub replace_settings_key: bool,
}

impl LocalConfig {
    /// Read the local credentials and optional settings key through the release's lookup.
    ///
    /// # Errors
    /// Returns a startup diagnostic if a required value is missing or malformed.
    pub fn read(lookup: impl Fn(&str) -> Option<String>) -> Result<Self, StartupError> {
        let session_key = session_key(lookup("PRISM3D_SESSION_KEY").as_deref())?;
        let providers = providers(
            lookup("PRISM3D_PROVIDERS_FILE").as_deref(),
            &Secrets {
                env: &lookup,
                ..Secrets::deployment()
            },
        )?;
        let (settings_key, replace_settings_key) = read_settings_key(lookup)?;
        Ok(Self {
            session_key,
            providers,
            settings_key,
            replace_settings_key,
        })
    }
}

/// Read the optional settings key for a local or Supervisor Host.
///
/// # Errors
/// Returns a startup diagnostic for an invalid file or replacement without a key.
pub fn read_settings_key(
    lookup: impl Fn(&str) -> Option<String>,
) -> Result<(Option<SettingsKey>, bool), StartupError> {
    let key = SettingsKey::configured(
        lookup("PRISM3D_SETTINGS_KEY_FILE").ok_or(env::VarError::NotPresent),
    )
    .map_err(StartupError::SettingsKeyFile)?;
    let replace = lookup("PRISM3D_SETTINGS_KEY_REPLACE").as_deref() == Some("true");
    if replace && key.is_none() {
        return Err(StartupError::SettingsKeyFile(
            "PRISM3D_SETTINGS_KEY_REPLACE requires PRISM3D_SETTINGS_KEY_FILE".into(),
        ));
    }
    Ok((key, replace))
}

/// Local sign-in and validated shared settings, ready to wire into a release.
pub struct PreparedLocal {
    /// The Host that serves sign-in and the release's shared settings.
    pub identity: Host,
    /// A settings key only if it can be used on this installation.
    pub settings_key: Option<Arc<SettingsKey>>,
    /// One-time enrollment code, present only during initial setup.
    pub setup_code: Option<String>,
}

/// Prepare a local Host using the release's already-migrated database,
/// validated public origin and ready shell document.
///
/// # Errors
/// Returns a startup diagnostic if the settings key, HTTP client or sign-in
/// store could not be prepared.
pub async fn prepare_local(
    config: LocalConfig,
    pool: PgPool,
    product: Product,
    public_url: String,
    web_index: Option<Arc<str>>,
) -> Result<PreparedLocal, StartupError> {
    let settings_key =
        super::checked_settings_key(&pool, config.settings_key, config.replace_settings_key)
            .await
            .map_err(StartupError::CheckSettingsKey)?;
    let http = http_client()?;
    let sign_in = LocalSignIn {
        session_key: config.session_key,
        providers: config.providers,
    };
    let setup_code = sign_in.prepare(&pool).await?;
    Ok(PreparedLocal {
        identity: sign_in.into_host(pool, product, public_url, web_index, http),
        settings_key: settings_key.map(Arc::new),
        setup_code,
    })
}

struct LocalSignIn {
    session_key: SessionKey,
    providers: Vec<Provider>,
}

impl LocalSignIn {
    async fn prepare(&self, pool: &PgPool) -> Result<Option<String>, StartupError> {
        Ok(sign_in::prepare(pool, &self.providers).await?)
    }

    fn into_host(
        self,
        pool: PgPool,
        product: Product,
        public_url: String,
        web_index: Option<Arc<str>>,
        http: reqwest::Client,
    ) -> Host {
        Host {
            product,
            pool,
            session_key: Arc::new(self.session_key),
            public_url,
            providers: Arc::new(self.providers),
            http,
            web_index,
        }
    }
}

fn session_key(value: Option<&str>) -> Result<SessionKey, StartupError> {
    value.and_then(decode_key).ok_or(StartupError::SessionKey)
}

fn providers(file: Option<&str>, secrets: &Secrets<'_>) -> Result<Vec<Provider>, StartupError> {
    read_providers_file(file, secrets).map_err(StartupError::ProvidersFile)
}

fn http_client() -> Result<reqwest::Client, StartupError> {
    const SIGN_IN_TIMEOUT: Duration = Duration::from_secs(10);
    Ok(reqwest::Client::builder()
        .timeout(SIGN_IN_TIMEOUT)
        .build()?)
}

/// Resolve the web build directory for the bundle.
pub fn web_root() -> PathBuf {
    resolve_web_root(
        env::var("PRISM3D_WEB_ROOT").ok().as_deref(),
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."),
    )
}

fn resolve_web_root(configured: Option<&str>, source_root: &Path) -> PathBuf {
    if let Some(root) = configured.map(str::trim).filter(|root| !root.is_empty()) {
        return PathBuf::from(root);
    }
    let local = Path::new("host/web/dist-release/workshop");
    let compiled = source_root.join(local);
    if compiled.join("index.html").is_file() {
        return compiled;
    }
    local.to_path_buf()
}

#[cfg(test)]
mod tests;
