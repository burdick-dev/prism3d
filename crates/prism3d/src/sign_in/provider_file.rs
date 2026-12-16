//! The identity providers a deployment lists in its providers file (ADR 0004). They are read once
//! at start and never edited in settings. Each provider is a TOML table under `providers`, named by
//! a key: the key gives the provider its id, so renaming it signs out whoever signed in with it.
//!
//! ```toml
//! [providers.github]
//! preset = "github"
//! client_id = "Iv1.abc"
//! client_secret_file = "/run/secrets/github-client-secret"
//!
//! [providers.kanidm]
//! name = "Aurora"
//! issuer = "https://idm.example/oauth2/openid/prism3d"
//! client_id = "prism3d"
//! client_secret_env = "KANIDM_CLIENT_SECRET"
//! ```

use std::collections::BTreeMap;
use std::path::Path;
use std::path::PathBuf;

use serde::Deserialize;
use uuid::Uuid;

use super::preset::presets;
use super::provider::NewProvider;
use super::provider::Provider;

/// Names provider ids, so a key always gives the same id.
const NAMESPACE: Uuid = Uuid::from_u128(0x5f0c_7a2e_4b1d_4c3a_9e6f_2d8b_1a7c_3e90);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    #[serde(default)]
    providers: BTreeMap<String, toml::Value>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    preset: Option<String>,
    name: Option<String>,
    protocol: Option<String>,
    issuer: Option<String>,
    authorize_url: Option<String>,
    token_url: Option<String>,
    user_url: Option<String>,
    scope: Option<String>,
    response_mode: Option<String>,
    client_id: String,
    client_secret_file: Option<PathBuf>,
    client_secret_env: Option<String>,
}

/// Where the deployment keeps what a provider's secret is read from.
pub struct Secrets<'a> {
    pub env: &'a dyn Fn(&str) -> Option<String>,
    pub file: &'a dyn Fn(&Path) -> std::io::Result<String>,
}

impl Secrets<'_> {
    /// The process environment and the file system.
    pub fn deployment() -> Secrets<'static> {
        Secrets {
            env: &|name| std::env::var(name).ok(),
            file: &|path| std::fs::read_to_string(path),
        }
    }
}

/// The providers in the file at `path`, or none without a path. A file that cannot be read, or a
/// provider in it that is not right, stops the start, and the error names the file.
pub fn read_providers_file(path: Option<&str>, secrets: &Secrets) -> Result<Vec<Provider>, String> {
    let Some(path) = path.filter(|path| !path.trim().is_empty()) else {
        return Ok(Vec::new());
    };
    (secrets.file)(Path::new(path))
        .map_err(|error| error.to_string())
        .and_then(|text| read_providers(&text, secrets))
        .map_err(|error| format!("PRISM3D_PROVIDERS_FILE {path}: {error}"))
}

/// The providers in `text`, in key order, each checked before the service starts. An error names
/// the provider it is about.
pub fn read_providers(text: &str, secrets: &Secrets) -> Result<Vec<Provider>, String> {
    let file: File = toml::from_str(text).map_err(|error| error.message().to_string())?;
    file.providers
        .into_iter()
        .map(|(key, table)| {
            table
                .try_into::<Entry>()
                .map_err(|error| error.message().to_string())
                .and_then(|entry| provider(&key, entry, secrets))
                .map_err(|error| format!("provider {key}: {error}"))
        })
        .collect()
}

fn provider(key: &str, entry: Entry, secrets: &Secrets) -> Result<Provider, String> {
    let client_secret = secret(&entry, secrets)?;
    let provider = match entry.preset.clone() {
        Some(preset) => from_preset(&preset, entry, client_secret)?,
        None => NewProvider {
            name: entry.name.ok_or("name is required without a preset")?,
            protocol: entry.protocol.unwrap_or_else(|| "oidc".to_string()),
            issuer_url: entry.issuer,
            authorize_url: entry.authorize_url,
            token_url: entry.token_url,
            user_url: entry.user_url,
            scope: entry.scope,
            response_mode: entry.response_mode.unwrap_or_else(|| "query".to_string()),
            client_id: entry.client_id,
            client_secret,
        },
    };
    provider.validate()?;
    Ok(provider.with_id(Uuid::new_v5(&NAMESPACE, key.as_bytes())))
}

/// A preset fills the protocol fields, so the entry may only name the provider and set its scope.
fn from_preset(preset: &str, entry: Entry, client_secret: String) -> Result<NewProvider, String> {
    let found = presets()
        .iter()
        .find(|known| known.name.eq_ignore_ascii_case(preset))
        .ok_or_else(|| format!("preset {preset} is not google, apple or github"))?;
    let set = [
        ("protocol", entry.protocol.is_some()),
        ("issuer", entry.issuer.is_some()),
        ("authorize_url", entry.authorize_url.is_some()),
        ("token_url", entry.token_url.is_some()),
        ("user_url", entry.user_url.is_some()),
        ("response_mode", entry.response_mode.is_some()),
    ];
    if let Some((field, _)) = set.iter().find(|(_, set)| *set) {
        return Err(format!("the {preset} preset sets {field}; leave it out"));
    }
    Ok(NewProvider {
        name: entry.name.unwrap_or_else(|| found.name.to_string()),
        protocol: found.protocol.to_string(),
        issuer_url: found.issuer_url.map(str::to_string),
        authorize_url: found.authorize_url.map(str::to_string),
        token_url: found.token_url.map(str::to_string),
        user_url: found.user_url.map(str::to_string),
        scope: entry.scope.or(found.scope.map(str::to_string)),
        response_mode: found.response_mode.to_string(),
        client_id: entry.client_id,
        client_secret,
    })
}

/// The client secret, read from the file or the environment variable the entry names: one of
/// them, never both. A secret file's trailing newline is not part of the secret.
fn secret(entry: &Entry, secrets: &Secrets) -> Result<String, String> {
    let secret = match (&entry.client_secret_file, &entry.client_secret_env) {
        (Some(path), None) => (secrets.file)(path)
            .map_err(|error| format!("client_secret_file {}: {error}", path.display()))?,
        (None, Some(name)) => {
            (secrets.env)(name).ok_or_else(|| format!("client_secret_env {name} is not set"))?
        }
        (Some(_), Some(_)) => {
            return Err("give client_secret_file or client_secret_env, not both".to_string());
        }
        (None, None) => return Err("client_secret_file or client_secret_env is required".into()),
    };
    Ok(secret.trim_end_matches(['\r', '\n']).to_string())
}

#[cfg(test)]
#[path = "provider_file_tests.rs"]
mod tests;
