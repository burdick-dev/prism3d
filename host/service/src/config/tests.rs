use std::env::VarError;
use std::error::Error;
use std::net::SocketAddr;

use super::{BundleConfig, HostDatabaseConfig, StartupError};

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
    let database = without("DATABASE_URL").unwrap().database;
    assert_eq!(database.postgres_url(), None);
    assert_eq!(database.sqlite_path(), std::path::Path::new("host.sqlite3"));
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
        Err(StartupError::DatabaseUrl)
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
        .connect_lazy(config.database.postgres_url().unwrap())
        .expect("identity database address");
    let index = "<!doctype html><title>Release</title>";
    tokio::fs::write(root.path().join("with-workflow.html"), index)
        .await
        .expect("selected release entry");
    let host = config
        .identity
        .into_host(pool.into(), root.path(), "with-workflow.html")
        .expect("identity host");
    assert_eq!(host.web_index.as_deref(), Some(index));
}

#[tokio::test]
async fn an_invalid_host_opt_in_never_opens_the_sqlite_file() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("isolated.sqlite3");
    let database = |url: Option<&str>| {
        HostDatabaseConfig::from_lookup(|name| match name {
            "DATABASE_URL" => url.map(str::to_owned),
            "PRISM3D_HOST_SQLITE_PATH" => Some(path.to_string_lossy().into_owned()),
            "PRISM3D_FILAMENT_DATABASE_URL" => Some("not a valid connection".into()),
            _ => None,
        })
    };
    assert!(matches!(
        database(Some(" ")),
        Err(StartupError::DatabaseUrl)
    ));
    assert!(matches!(
        database(Some("sqlite:host.sqlite3")),
        Err(StartupError::DatabaseUrl)
    ));
    assert!(
        database(Some("postgres://["))
            .unwrap()
            .connect()
            .await
            .is_err()
    );
    assert!(!path.exists());

    let sqlite = database(None).unwrap();
    assert_eq!(sqlite.sqlite_path(), path);
    assert!(sqlite.connect_existing().await.is_err());
    assert!(!path.exists());
    let pool = sqlite.connect().await.unwrap();
    crate::migrate(&pool).await.unwrap();
    assert!(path.exists());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;

        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o077, 0, "new Host files are private");
    }
    assert_eq!(pool.engine(), crate::HostEngine::Sqlite);
    assert!(crate::validate_local_database(&pool).await.unwrap());
    let reopened = sqlite.connect_existing().await.unwrap();
    assert!(crate::validate_local_database(&reopened).await.unwrap());
}

#[tokio::test]
async fn opening_a_host_file_never_creates_unconfigured_parent_directories() {
    let directory = tempfile::tempdir().unwrap();
    let missing = directory.path().join("missing");
    let path = missing.join("host.sqlite3");
    let config = HostDatabaseConfig::from_lookup(|name| {
        (name == "PRISM3D_HOST_SQLITE_PATH").then(|| path.to_string_lossy().into_owned())
    })
    .unwrap();
    assert!(config.connect().await.is_err());
    assert!(!missing.exists());
}

#[test]
fn sqlite_requires_a_file_and_postgres_does_not_read_its_path() {
    for path in [" ", ":memory:"] {
        let lookup = |name: &str| (name == "PRISM3D_HOST_SQLITE_PATH").then(|| path.into());
        assert!(matches!(
            HostDatabaseConfig::from_lookup(lookup),
            Err(StartupError::DatabasePath)
        ));
        let pg = HostDatabaseConfig::from_lookup(|name| match name {
            "DATABASE_URL" => Some("postgres://localhost/host".into()),
            _ => lookup(name),
        })
        .unwrap();
        assert_eq!(pg.postgres_url(), Some("postgres://localhost/host"));
    }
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
