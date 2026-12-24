use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::community::Registration;
use crate::discover::communities;
use crate::library::{Inboxes, ManagedStorage, Storage, StorageKey, SupportFolders};
use crate::vault::Vault;

pub struct Config {
    pub(crate) community: Option<Registration>,
    pub(crate) builtin: Vec<communities::Entry>,
    pub(crate) vault: Option<Vault>,
    pub(crate) searxng: bool,
    pub(crate) serper: bool,
    pub(crate) web_root: Option<PathBuf>,
    pub(crate) storage: Storage,
    pub(crate) storage_key: Option<StorageKey>,
    pub(crate) storage_roots: BTreeMap<String, PathBuf>,
    pub(crate) managed_storage: Option<ManagedStorage>,
    pub(crate) support_folders: SupportFolders,
    pub(crate) inboxes: Inboxes,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            community: None,
            builtin: communities::defaults(),
            vault: None,
            searxng: false,
            serper: false,
            web_root: None,
            storage: Storage::default(),
            storage_key: None,
            storage_roots: BTreeMap::new(),
            managed_storage: None,
            support_folders: SupportFolders::default(),
            inboxes: Inboxes::default(),
        }
    }
}

impl Config {
    /// Supply the single release-owned Storage capability, not a destination
    /// credential or an end-user's authority.
    #[must_use]
    pub fn with_managed_storage(mut self, storage: ManagedStorage) -> Self {
        self.managed_storage = Some(storage);
        self
    }

    pub fn from_lookup(lookup: impl Fn(&str) -> Option<String>) -> Result<Self, String> {
        Self::from_deployment(lookup, None)
    }

    /// Load deployment settings and include the release's private default root
    /// in the root registry and Inbox exclusions.
    ///
    /// # Errors
    ///
    /// Refuses conflicting paths or an Inbox overlapping the private data directory.
    pub fn from_lookup_with_default_root(
        lookup: impl Fn(&str) -> Option<String>,
        root_key: &str,
        root: PathBuf,
    ) -> Result<Self, String> {
        Self::from_deployment(lookup, Some((root_key, root)))
    }

    /// Deployment-supplied root keys, never a browser-facing path listing.
    #[must_use]
    pub fn storage_roots(&self) -> &BTreeMap<String, PathBuf> {
        &self.storage_roots
    }

    fn from_deployment(
        lookup: impl Fn(&str) -> Option<String>,
        default_root: Option<(&str, PathBuf)>,
    ) -> Result<Self, String> {
        let managed_release = default_root.is_some();
        let mut config = Self {
            community: Registration::from_lookup(&lookup),
            searxng: lookup("PROJECT_SEARXNG_ENABLED").as_deref() == Some("true"),
            serper: lookup("PROJECT_SERPER_ENABLED").as_deref() == Some("true"),
            ..Self::default()
        };
        if let Some(raw) = lookup("PROJECT_DISCOVER_KEY").filter(|s| !s.is_empty()) {
            config.vault = Some(
                Vault::from_base64(&raw)
                    .ok_or("PROJECT_DISCOVER_KEY must be 32 bytes in base64")?,
            );
        }
        if let Some(raw) = lookup("PROJECT_DISCOVER_COMMUNITIES").filter(|s| !s.is_empty()) {
            config.builtin = serde_json::from_str(&raw)
                .ok()
                .and_then(communities::normalize)
                .ok_or(
                    "PROJECT_DISCOVER_COMMUNITIES must list distinct community names and domains",
                )?;
        }
        config.web_root = lookup("PROJECT_WEB_ROOT")
            .filter(|s| !s.is_empty())
            .map(PathBuf::from);
        config.configure_storage(&lookup, default_root)?;
        // The release constructor never takes the legacy bucket or vault path.
        if !managed_release {
            config.configure_legacy_storage(lookup);
        }
        Ok(config)
    }

    fn configure_legacy_storage(&mut self, lookup: impl Fn(&str) -> Option<String>) {
        let bundled_credentials = lookup("PROJECT_BUILTIN_S3_CREDENTIALS_DIR")
            .filter(|s| !s.is_empty())
            .map(PathBuf::from);
        if let Some(path) = lookup("PROJECT_STORAGE_SETTINGS_KEY_FILE").filter(|s| !s.is_empty()) {
            self.storage_key = StorageKey::from_file(path.as_ref());
            if self.storage_key.is_none() {
                tracing::warn!("Projects could not read a valid storage settings key file");
            }
        }
        self.storage = Storage::from_lookup(lookup, bundled_credentials.as_deref());
    }

    fn configure_storage(
        &mut self,
        lookup: impl Fn(&str) -> Option<String>,
        default_root: Option<(&str, PathBuf)>,
    ) -> Result<(), String> {
        if let Some(raw) = lookup("PROJECT_STORAGE_ROOTS").filter(|s| !s.is_empty()) {
            self.storage_roots = storage_roots(&raw)?;
        }
        let private_data = default_root
            .map(|(key, root)| add_default_root(&mut self.storage_roots, key, root))
            .transpose()?;
        if let Some(raw) = lookup("PROJECT_SUPPORT_FOLDERS").filter(|s| !s.is_empty()) {
            self.support_folders = SupportFolders::parse(&raw)?;
        }
        if let Some(raw) = lookup("PROJECT_INBOXES").filter(|s| !s.is_empty()) {
            let mut excluded = self.storage_roots.clone();
            if let Some(path) = private_data {
                excluded.insert(String::new(), path);
            }
            self.inboxes = Inboxes::parse(&raw, &excluded)?;
        }
        Ok(())
    }
}

fn add_default_root(
    roots: &mut BTreeMap<String, PathBuf>,
    key: &str,
    root: PathBuf,
) -> Result<PathBuf, String> {
    let parent = root
        .parent()
        .filter(|path| absolute_directory(path))
        .ok_or("Storage needs a private local data directory")?;
    if !valid_root(key, &root)
        || roots.contains_key(key)
        || roots
            .values()
            .any(|path| parent.starts_with(path) || path.starts_with(parent))
    {
        return Err("A named Storage root overlaps the private Storage data directory".into());
    }
    let parent = parent.to_owned();
    roots.insert(key.to_owned(), root);
    Ok(parent)
}

pub(crate) fn valid_root(name: &str, path: &Path) -> bool {
    valid_root_name(name) && absolute_directory(path)
}

fn valid_root_name(name: &str) -> bool {
    (1..=80).contains(&name.chars().count())
        && name == name.trim()
        && !name
            .chars()
            .any(|c| c.is_control() || matches!(c, '/' | '\\'))
}

fn absolute_directory(path: &Path) -> bool {
    path.is_absolute()
        && path.parent().is_some()
        && !path.as_os_str().as_encoded_bytes().contains(&0)
        && !path
            .components()
            .any(|c| c == std::path::Component::ParentDir)
}

fn storage_roots(raw: &str) -> Result<BTreeMap<String, PathBuf>, String> {
    const INVALID: &str =
        "PROJECT_STORAGE_ROOTS must map root names to dedicated absolute directories";
    let roots: BTreeMap<String, PathBuf> =
        serde_json::from_str(raw).map_err(|_parse_error| INVALID)?;
    for (name, path) in &roots {
        if !valid_root(name, path)
            || roots
                .iter()
                .any(|(other, dir)| other != name && path.starts_with(dir))
        {
            return Err(INVALID.into());
        }
    }
    Ok(roots)
}

#[cfg(test)]
mod tests {
    use super::{Config, Storage};

    #[test]
    fn support_folder_overrides_cannot_replace_core_folders_or_name_paths() {
        let config = |value: &str| {
            Config::from_lookup(|name| (name == "PROJECT_SUPPORT_FOLDERS").then(|| value.into()))
        };
        assert!(config(r#"{"documents":"Build notes","extras":"Hardware"}"#).is_ok());
        for invalid in [
            r#"{"models":"Design"}"#,
            r#"{"documents":"../outside"}"#,
            r#"{"images":"plates"}"#,
            r#"{"images":"PROJECT.JSON"}"#,
            r#"{"extras":"documents"}"#,
            r#"{"images":"NUL"}"#,
            r#"{"extras":""}"#,
        ] {
            assert!(config(invalid).is_err(), "accepted {invalid}");
        }
    }

    #[test]
    fn inboxes_require_explicit_access_and_separate_server_directories() {
        let config = |inboxes: &str| {
            Config::from_lookup(|name| match name {
                "PROJECT_STORAGE_ROOTS" => Some(r#"{"Library":"/data/library"}"#.into()),
                "PROJECT_INBOXES" => Some(inboxes.into()),
                _ => None,
            })
        };
        for invalid in [
            r#"{"Open":{"path":"/input"}}"#,
            r#"{"Open":{"path":"/input","access":"all"}}"#,
            r#"{"Open":{"path":"/input","access":[]}}"#,
            r#"{"Open":{"path":"/input","access":["unknown"]}}"#,
            r#"{"Bad/Name":{"path":"/input","access":"workshop"}}"#,
            r#"{"Shared":{"path":"relative","access":"workshop"}}"#,
            r#"{"Shared":{"path":"/data","access":"workshop"}}"#,
            r#"{"Shared":{"path":"/data/library","access":"workshop"}}"#,
            r#"{"Shared":{"path":"/data/library/other","access":"workshop"}}"#,
            r#"{"A":{"path":"/input","access":"workshop"},"B":{"path":"/input/private","access":"workshop"}}"#,
        ] {
            assert!(config(invalid).is_err(), "accepted {invalid}");
        }
        assert!(config(r#"{"Shared":{"path":"/data/incoming","access":"workshop"}}"#).is_ok());
    }

    #[test]
    fn managed_roots_are_dedicated_absolute_paths() {
        for invalid in [
            r#"{"A":"relative"}"#,
            r#"{"A":"/"}"#,
            r#"{"A":"/a/../b"}"#,
            r#"{"A":"/a\u0000b"}"#,
            r#"{"A":"/a","B":"/a/b"}"#,
        ] {
            assert!(super::storage_roots(invalid).is_err());
        }
        assert!(super::storage_roots(r#"{"My NAS":"/data/models"}"#).is_ok());
    }

    fn bundled_credentials() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        write_test_key(dir.path(), "access-key");
        write_test_key(dir.path(), "secret-key");
        dir
    }

    fn write_test_key(dir: &std::path::Path, name: &str) {
        std::fs::write(dir.join(name), uuid::Uuid::new_v4().simple().to_string()).unwrap();
    }

    #[test]
    fn bundled_storage_uses_the_local_credential_files() {
        let dir = bundled_credentials();
        let config = Config::from_lookup(|name| {
            (name == "PROJECT_BUILTIN_S3_CREDENTIALS_DIR")
                .then(|| dir.path().to_str().unwrap().to_owned())
        })
        .unwrap();
        assert!(matches!(config.storage, Storage::Bundled(Some(_))));
    }

    #[test]
    fn missing_bundled_credentials_leave_projects_config_usable() {
        let dir = bundled_credentials();
        std::fs::remove_file(dir.path().join("secret-key")).unwrap();
        let config = Config::from_lookup(|name| {
            (name == "PROJECT_BUILTIN_S3_CREDENTIALS_DIR")
                .then(|| dir.path().to_str().unwrap().to_owned())
        })
        .unwrap();
        assert!(matches!(config.storage, Storage::Bundled(None)));
    }

    #[test]
    fn an_explicit_endpoint_without_a_bucket_does_not_select_bundled_storage() {
        let dir = bundled_credentials();
        let config = Config::from_lookup(|name| match name {
            "PROJECT_BUILTIN_S3_CREDENTIALS_DIR" => Some(dir.path().to_str().unwrap().to_owned()),
            "PROJECT_S3_ENDPOINT" => Some("https://s3.example.test".into()),
            _ => None,
        })
        .unwrap();
        assert!(matches!(config.storage, Storage::Misconfigured));
    }

    #[test]
    fn external_storage_never_falls_back_to_bundled_credentials() {
        let dir = bundled_credentials();
        let config = |use_explicit_credentials| {
            Config::from_lookup(|name| match name {
                "PROJECT_BUILTIN_S3_CREDENTIALS_DIR" => {
                    Some(dir.path().to_str().unwrap().to_owned())
                }
                "PROJECT_S3_BUCKET" => Some("external-projects".into()),
                "PROJECT_S3_ENDPOINT" => Some("https://s3.example.test".into()),
                "PROJECT_S3_ACCESS_KEY_ID" | "PROJECT_S3_SECRET_ACCESS_KEY"
                    if use_explicit_credentials =>
                {
                    Some(uuid::Uuid::new_v4().simple().to_string())
                }
                _ => None,
            })
            .unwrap()
        };
        assert!(matches!(config(false).storage, Storage::Misconfigured));
        assert!(matches!(config(true).storage, Storage::Configured(_)));
    }

    #[test]
    fn configure_default_communities_and_reject_invalid_deployment_values() {
        let config = Config::from_lookup(|name| {
            (name == "PROJECT_DISCOVER_COMMUNITIES")
                .then(|| r#"[{"name":"Local makers","domain":"Models.Example"}]"#.into())
        })
        .unwrap();
        assert_eq!(config.builtin.len(), 1);
        assert_eq!(config.builtin[0].domain, "models.example");
        for (name, value) in [
            ("PROJECT_DISCOVER_KEY", "not-a-base64-key"),
            (
                "PROJECT_DISCOVER_COMMUNITIES",
                r#"[{"name":"Invalid","domain":"a.local"}]"#,
            ),
        ] {
            assert!(Config::from_lookup(|key| (key == name).then(|| value.into())).is_err());
        }
    }
}
