use std::path::Path;

use super::FileError;
use super::ListError;
use super::Problem;
use super::Secrets;
use super::providers;
use super::providers_file;
use super::read_providers;
use super::read_providers_file;

/// A deployment whose environment holds `KANIDM_SECRET` and whose disk holds `/run/secrets/github`.
fn read(text: &str) -> Result<Vec<super::Provider>, String> {
    listed(text).map_err(|error| error.to_string())
}

/// What is wrong with the one provider `text` lists, and that provider's key.
fn problem(text: &str) -> (String, Problem) {
    match listed(text) {
        Err(ListError::Provider { key, problem }) => (key, problem),
        other => panic!("a refused provider, not {other:?}"),
    }
}

fn listed(text: &str) -> Result<Vec<super::Provider>, ListError> {
    let env = |name: &str| (name == "KANIDM_SECRET").then(|| "kanidm-secret".to_string());
    let file = |path: &Path| {
        if path == Path::new("/run/secrets/github") {
            Ok("github-secret\n".to_string())
        } else {
            Err(std::io::Error::from(std::io::ErrorKind::NotFound))
        }
    };
    providers(
        text,
        &Secrets {
            env: &env,
            file: &file,
        },
    )
}

const GITHUB: &str = r#"
[providers.github]
preset = "github"
client_id = "Iv1.abc"
client_secret_file = "/run/secrets/github"
"#;

const KANIDM: &str = r#"
[providers.kanidm]
name = "Aurora"
issuer = "https://idm.example/oauth2/openid/prism3d"
client_id = "prism3d"
client_secret_env = "KANIDM_SECRET"
"#;

#[test]
fn a_preset_fills_the_protocol_and_the_secret_comes_from_its_file() {
    let providers = read(GITHUB).unwrap();
    let [github] = providers.as_slice() else {
        panic!("one provider, not {providers:?}");
    };
    assert_eq!(github.name, "GitHub");
    assert_eq!(github.protocol, "oauth2");
    assert_eq!(
        github.user_url.as_deref(),
        Some("https://api.github.com/user")
    );
    assert_eq!(github.client_id, "Iv1.abc");
    assert_eq!(github.client_secret, "github-secret");
}

#[test]
fn any_issuer_works_with_its_secret_from_an_environment_variable() {
    let providers = read(KANIDM).unwrap();
    assert_eq!(providers[0].name, "Aurora");
    assert_eq!(providers[0].protocol, "oidc");
    assert_eq!(
        providers[0].issuer(),
        "https://idm.example/oauth2/openid/prism3d"
    );
    assert_eq!(providers[0].client_secret, "kanidm-secret");
}

#[test]
fn a_key_gives_a_provider_the_same_id_on_every_start() {
    let both = format!("{GITHUB}{KANIDM}");
    let first = read(&both).unwrap();
    let again = read(&both).unwrap();
    assert_eq!(first.len(), 2);
    assert_eq!(first[0].id, again[0].id);
    assert_eq!(first[1].id, again[1].id);
    assert_ne!(first[0].id, first[1].id);
    let renamed = read(&GITHUB.replace("providers.github", "providers.gh")).unwrap();
    assert_ne!(renamed[0].id, first[0].id);
}

#[test]
fn no_file_contents_means_no_providers() {
    assert!(read("").unwrap().is_empty());
}

#[test]
fn a_provider_takes_its_secret_from_exactly_one_place() {
    let both = GITHUB.replace(
        "client_id",
        "client_secret_env = \"KANIDM_SECRET\"\nclient_id",
    );
    assert_eq!(
        read(&both).unwrap_err(),
        "provider github: give client_secret_file or client_secret_env, not both"
    );
    let neither = GITHUB.replace("client_secret_file = \"/run/secrets/github\"\n", "");
    assert_eq!(
        read(&neither).unwrap_err(),
        "provider github: client_secret_file or client_secret_env is required"
    );
}

#[test]
fn a_secret_that_cannot_be_read_stops_the_start_and_says_where_it_looked() {
    let unset = KANIDM.replace("KANIDM_SECRET", "MISSING");
    assert_eq!(
        read(&unset).unwrap_err(),
        "provider kanidm: client_secret_env MISSING is not set"
    );
    let missing = GITHUB.replace("/run/secrets/github", "/run/secrets/gone");
    let (key, problem) = problem(&missing);
    assert_eq!(key, "github");
    let Problem::SecretFile { path, source } = problem else {
        panic!("an unreadable secret file, not {problem:?}");
    };
    assert_eq!(path, Path::new("/run/secrets/gone"));
    assert_eq!(source.kind(), std::io::ErrorKind::NotFound);
}

#[test]
fn a_preset_is_not_overridden_by_protocol_fields() {
    let overridden = GITHUB.replace(
        "client_id",
        "user_url = \"https://evil.example/user\"\nclient_id",
    );
    assert_eq!(
        read(&overridden).unwrap_err(),
        "provider github: the github preset sets user_url; leave it out"
    );
    let unknown = GITHUB.replace("\"github\"", "\"gitlab\"");
    assert_eq!(
        read(&unknown).unwrap_err(),
        "provider github: preset gitlab is not google, apple or github"
    );
}

#[test]
fn a_provider_without_a_preset_is_checked_like_any_other() {
    let nameless = KANIDM.replace("name = \"Aurora\"\n", "");
    assert_eq!(
        read(&nameless).unwrap_err(),
        "provider kanidm: name is required without a preset"
    );
    let plain = KANIDM.replace("https://idm.example", "http://idm.example");
    assert_eq!(
        read(&plain).unwrap_err(),
        "provider kanidm: issuer URL must be https, or http on localhost"
    );
}

#[test]
fn a_field_the_file_does_not_know_is_refused() {
    let typo = KANIDM.replace("issuer =", "isuer =");
    let (key, problem) = problem(&typo);
    assert_eq!(key, "kanidm");
    assert!(matches!(problem, Problem::Shape(_)), "{problem:?}");
}

#[test]
fn a_provider_missing_a_field_or_giving_the_wrong_type_is_named() {
    let idless = KANIDM.replace("client_id = \"prism3d\"\n", "");
    let numbered = KANIDM.replace("\"prism3d\"", "5");
    for wrong in [idless, numbered] {
        let (key, problem) = problem(&wrong);
        assert_eq!(key, "kanidm");
        assert!(matches!(problem, Problem::Shape(_)), "{problem:?}");
    }
}

#[test]
fn the_providers_file_is_optional_and_an_unreadable_one_is_named() {
    let none = |_: &str| None;
    let disk = |path: &Path| {
        if path == Path::new("/etc/prism3d/providers.toml") {
            Ok(GITHUB.to_string())
        } else if path == Path::new("/run/secrets/github") {
            Ok("github-secret".to_string())
        } else {
            Err(std::io::Error::from(std::io::ErrorKind::NotFound))
        }
    };
    let secrets = Secrets {
        env: &none,
        file: &disk,
    };
    assert!(read_providers_file(None, &secrets).unwrap().is_empty());
    assert!(read_providers_file(Some(" "), &secrets).unwrap().is_empty());
    let listed = read_providers_file(Some("/etc/prism3d/providers.toml"), &secrets).unwrap();
    assert_eq!(listed[0].name, "GitHub");
    let error = providers_file(Some("/etc/prism3d/gone.toml"), &secrets).unwrap_err();
    let FileError::Unreadable { path, source } = error else {
        panic!("an unreadable file, not {error:?}");
    };
    assert_eq!(path, Path::new("/etc/prism3d/gone.toml"));
    assert_eq!(source.kind(), std::io::ErrorKind::NotFound);
}

#[test]
fn a_deployment_reads_secrets_from_its_disk_and_its_environment() {
    let path = std::env::temp_dir().join(format!("prism3d-secret-{}", std::process::id()));
    std::fs::write(&path, "disk-secret\n").unwrap();
    let on_disk = GITHUB.replace("/run/secrets/github", &path.display().to_string());
    let read = read_providers(&on_disk, &Secrets::deployment());
    std::fs::remove_file(&path).unwrap();
    assert_eq!(read.unwrap()[0].client_secret, "disk-secret");
    let unset = KANIDM.replace("KANIDM_SECRET", "PRISM3D_TEST_SECRET_NEVER_SET");
    assert_eq!(
        read_providers(&unset, &Secrets::deployment()).unwrap_err(),
        "provider kanidm: client_secret_env PRISM3D_TEST_SECRET_NEVER_SET is not set"
    );
}
