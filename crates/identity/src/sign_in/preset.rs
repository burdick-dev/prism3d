/// The protocol fields a providers file fills by naming a preset. Not a login implementation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct Preset {
    pub name: &'static str,
    pub protocol: &'static str,
    pub issuer_url: Option<&'static str>,
    pub authorize_url: Option<&'static str>,
    pub token_url: Option<&'static str>,
    pub user_url: Option<&'static str>,
    pub scope: Option<&'static str>,
    pub response_mode: &'static str,
}

pub fn presets() -> &'static [Preset] {
    &[
        Preset {
            name: "Google",
            protocol: "oidc",
            issuer_url: Some("https://accounts.google.com"),
            authorize_url: None,
            token_url: None,
            user_url: None,
            // Google refuses `openid` alone. The name it then sends is not kept.
            scope: Some("openid profile"),
            response_mode: "query",
        },
        Preset {
            name: "Apple",
            protocol: "oidc",
            issuer_url: Some("https://appleid.apple.com"),
            authorize_url: None,
            token_url: None,
            user_url: None,
            scope: Some("openid"),
            response_mode: "form_post",
        },
        Preset {
            name: "GitHub",
            protocol: "oauth2",
            issuer_url: None,
            authorize_url: Some("https://github.com/login/oauth/authorize"),
            token_url: Some("https://github.com/login/oauth/access_token"),
            user_url: Some("https://api.github.com/user"),
            scope: None,
            response_mode: "query",
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::presets;

    #[test]
    fn presets_only_fill_protocol_fields() {
        let presets = presets();
        assert_eq!(presets.len(), 3);
        let google = presets
            .iter()
            .find(|preset| preset.name == "Google")
            .unwrap();
        let apple = presets
            .iter()
            .find(|preset| preset.name == "Apple")
            .unwrap();
        let github = presets
            .iter()
            .find(|preset| preset.name == "GitHub")
            .unwrap();
        assert_eq!(google.protocol, "oidc");
        assert_eq!(apple.protocol, "oidc");
        assert_eq!(apple.response_mode, "form_post");
        assert_eq!(github.protocol, "oauth2");
        assert!(github.user_url.is_some());
        assert!(google.issuer_url.is_some());
        assert!(
            presets
                .iter()
                .all(|preset| preset.authorize_url.is_none() || preset.protocol == "oauth2")
        );
    }
}
