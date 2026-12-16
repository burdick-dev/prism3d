use std::path::PathBuf;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;

use crate::discover::communities;
use crate::discover::credentials::Vault;

pub struct Config {
    pub(crate) builtin: Vec<communities::Entry>,
    pub(crate) vault: Option<Vault>,
    pub(crate) web_root: Option<PathBuf>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            builtin: communities::defaults(),
            vault: None,
            web_root: None,
        }
    }
}

impl Config {
    pub fn from_lookup(lookup: impl Fn(&str) -> Option<String>) -> Result<Self, String> {
        let mut config = Self::default();
        if let Some(raw) = lookup("PROJECT_DISCOVER_KEY").filter(|s| !s.is_empty()) {
            let key = STANDARD
                .decode(raw)
                .ok()
                .and_then(|raw| raw.try_into().ok())
                .ok_or("PROJECT_DISCOVER_KEY must be 32 bytes in base64")?;
            config.vault = Some(Vault(key));
        }
        if let Some(raw) = lookup("PROJECT_DISCOVER_COMMUNITIES").filter(|s| !s.is_empty()) {
            config.builtin = serde_json::from_str(&raw)
                .ok()
                .and_then(|entries| communities::normalize(entries, &[]))
                .ok_or(
                    "PROJECT_DISCOVER_COMMUNITIES must list distinct community names and domains",
                )?;
        }
        config.web_root = lookup("PROJECT_WEB_ROOT")
            .filter(|s| !s.is_empty())
            .map(PathBuf::from);
        Ok(config)
    }
}

#[cfg(test)]
mod tests {
    use super::Config;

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
