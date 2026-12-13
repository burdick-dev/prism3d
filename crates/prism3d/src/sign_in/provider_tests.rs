use super::NewProvider;
use super::acceptable_url;
use super::public_origin;

fn oidc() -> NewProvider {
    NewProvider {
        name: "Google".to_string(),
        protocol: "oidc".to_string(),
        issuer_url: Some("https://accounts.google.com".to_string()),
        authorize_url: None,
        token_url: None,
        user_url: None,
        scope: None,
        response_mode: "query".to_string(),
        client_id: "id".to_string(),
        client_secret: "secret".to_string(),
        enabled: true,
    }
}

fn oauth2() -> NewProvider {
    let url = |path: &str| Some(format!("https://git.example/{path}"));
    NewProvider {
        protocol: "oauth2".to_string(),
        issuer_url: None,
        authorize_url: url("authorize"),
        token_url: url("token"),
        user_url: url("user"),
        ..oidc()
    }
}

#[test]
fn a_provider_needs_its_name_and_credentials() {
    let required = "name, client id, and client secret are required";
    assert_eq!(oidc().validate(), Ok(()));
    for blank in [
        NewProvider {
            name: "  ".to_string(),
            ..oidc()
        },
        NewProvider {
            client_id: String::new(),
            ..oidc()
        },
        NewProvider {
            client_secret: String::new(),
            ..oidc()
        },
    ] {
        assert_eq!(blank.validate(), Err(required));
    }
}

#[test]
fn a_provider_takes_a_known_response_mode_and_protocol() {
    let form_post = NewProvider {
        response_mode: "form_post".to_string(),
        ..oidc()
    };
    assert_eq!(form_post.validate(), Ok(()));
    let fragment = NewProvider {
        response_mode: "fragment".to_string(),
        ..oidc()
    };
    assert_eq!(
        fragment.validate(),
        Err("response mode must be query or form_post")
    );
    let saml = NewProvider {
        protocol: "saml".to_string(),
        ..oidc()
    };
    assert_eq!(saml.validate(), Err("protocol must be oidc or oauth2"));
}

#[test]
fn an_oidc_provider_needs_an_acceptable_issuer() {
    let without = NewProvider {
        issuer_url: None,
        ..oidc()
    };
    assert_eq!(
        without.validate(),
        Err("an OIDC provider needs an issuer URL")
    );
    let plain = NewProvider {
        issuer_url: Some("http://issuer.example".to_string()),
        ..oidc()
    };
    assert_eq!(
        plain.validate(),
        Err("issuer URL must be https, or http on localhost")
    );
    let local = NewProvider {
        issuer_url: Some("http://localhost:8080".to_string()),
        ..oidc()
    };
    assert_eq!(local.validate(), Ok(()));
}

#[test]
fn an_oauth_provider_needs_all_three_acceptable_urls() {
    assert_eq!(oauth2().validate(), Ok(()));
    let missing = "an OAuth provider needs authorize, token, and user URLs";
    for lacking in [
        NewProvider {
            authorize_url: None,
            ..oauth2()
        },
        NewProvider {
            token_url: None,
            ..oauth2()
        },
        NewProvider {
            user_url: None,
            ..oauth2()
        },
    ] {
        assert_eq!(lacking.validate(), Err(missing));
    }
    let plain = NewProvider {
        token_url: Some("http://git.example/token".to_string()),
        ..oauth2()
    };
    assert_eq!(
        plain.validate(),
        Err("provider URLs must be https, or http on localhost")
    );
}

#[test]
fn urls_with_a_bad_scheme_host_or_character_are_refused() {
    for refused in [
        "",
        "ftp://accounts.google.com",
        "https://",
        "http://",
        "https://user@accounts.google.com",
        "https://accounts.google.com/#fragment",
        "https://accounts.google.com/a b",
        "https://accounts.google.com\\evil",
        "https://:8080/path",
        "https:///path",
        "https://[::1",
        "https://[]/path",
        "http://[2001:db8::1]/token",
        "http://localhost.example/token",
    ] {
        assert!(!acceptable_url(refused), "{refused} was accepted");
    }
}

#[test]
fn loopback_hosts_may_use_http_in_any_form() {
    for accepted in [
        "http://localhost",
        "http://localhost:8080/token",
        "http://localhost/path?query=1",
        "http://127.0.0.1",
        "http://[::1]:8080/token",
        "https://[2001:db8::1]/token",
        "https://accounts.google.com/.well-known?x=1",
    ] {
        assert!(acceptable_url(accepted), "{accepted} was refused");
    }
}

#[test]
fn urls_are_https_or_loopback() {
    assert!(acceptable_url("https://accounts.google.com"));
    assert!(acceptable_url("http://127.0.0.1:8080/token"));
    assert!(!acceptable_url("http://issuer.example/token"));
    assert!(!acceptable_url("https://#invalid"));
    assert_eq!(
        public_origin("https://workshop.example/"),
        Some("https://workshop.example".to_string())
    );
    assert!(public_origin("http://workshop.example").is_none());
    assert!(public_origin("https://workshop.example/app").is_none());
    assert!(public_origin("http://127.0.0.1:8080").is_some());
    assert!(public_origin("https://workshop.example:bad").is_none());
    assert!(public_origin("https://workshop.example:99999").is_none());
}
