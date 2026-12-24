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
    tokio::fs::write(root.path().join("with-workflow.html"), index)
        .await
        .expect("selected release entry");
    let host = config
        .identity
        .into_host(pool, root.path(), "with-workflow.html")
        .expect("identity host");
    assert_eq!(host.web_index.as_deref(), Some(index));
}

#[test]
fn web_root_preserves_the_installed_override_and_defaults_to_packaged_workshop_not_bare_host() {
    let source = tempfile::tempdir().expect("source root");
    let bare = source.path().join("host/web/dist");
    std::fs::create_dir_all(&bare).expect("bare web root");
    std::fs::write(bare.join("index.html"), "<title>Bare host</title>").expect("bare index");
    let local = std::path::Path::new("host/web/dist-release/workshop");
    assert_eq!(super::resolve_web_root(None, source.path()), local);
    let compiled = source.path().join(local);
    std::fs::create_dir_all(&compiled).expect("temp web root");
    std::fs::write(compiled.join("index.html"), "<div id=\"root\"></div>").expect("index");
    assert_eq!(
        super::resolve_web_root(Some("/app/web/dist"), source.path()),
        std::path::PathBuf::from("/app/web/dist")
    );
    assert_eq!(super::resolve_web_root(Some("  "), source.path()), compiled);
}
