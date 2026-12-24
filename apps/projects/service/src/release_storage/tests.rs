use super::*;
use aws_sdk_s3::config::{BehaviorVersion, Credentials, Region};
use project_service::Database;
use reqwest::multipart::{Form, Part};
use serde_json::{Value, json};
use sqlx::{Connection, SqliteConnection};
use testcontainers::core::wait::HttpWaitStrategy;
use testcontainers::core::{IntoContainerPort, WaitFor};
use testcontainers::runners::AsyncRunner;
use testcontainers::{ContainerAsync, GenericImage, ImageExt};

fn fixture() -> (tempfile::TempDir, PathBuf, BTreeMap<String, PathBuf>) {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().canonicalize().unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).unwrap();
    let root = path.join("library");
    std::fs::create_dir(&root).unwrap();
    let roots = BTreeMap::from([("Workshop Library".into(), root)]);
    (temp, path, roots)
}

#[tokio::test]
async fn fresh_local_install_keeps_one_catalog_and_the_same_default_across_restart() {
    let (_temp, path, roots) = fixture();
    let database = Database::Sqlite(path.join("projects.sqlite3"));
    let selected = || Catalog::select(Err(VarError::NotPresent), &database).unwrap();
    let (registry, lineage, initial, lock) = open(&path, selected(), roots.clone()).await.unwrap();
    assert_eq!(
        registry.location(initial).await.unwrap().name,
        "Workshop Library"
    );
    assert!(registry.open(initial).await.is_ok());
    assert!(path.join("catalog.sqlite3").is_file());
    assert!(!path.join("library/catalog.sqlite3").exists());
    assert!(matches!(
        open(&path, selected(), roots.clone()).await,
        Err(Error::AlreadyRunning)
    ));
    drop((registry, lock));
    let (registry, restarted_lineage, restarted_initial, _lock) =
        open(&path, selected(), roots).await.unwrap();
    assert_eq!((restarted_lineage, restarted_initial), (lineage, initial));
    assert!(registry.open(initial).await.is_ok());
}

#[tokio::test]
async fn postgres_keeps_the_same_library_on_local_disk_without_creating_a_sqlite_catalog() {
    let (_temp, path, roots) = fixture();
    let postgres = test_support::postgres().await;
    let projects = Database::Sqlite(path.join("projects.sqlite3"));
    let selected = || Catalog::select(Ok(postgres.url.clone()), &projects).unwrap();
    let (registry, lineage, initial, lock) = open(&path, selected(), roots.clone()).await.unwrap();
    let original = registry.location(initial).await.unwrap();
    let versions: Vec<i64> =
        sqlx::query_scalar("SELECT version FROM _sqlx_migrations ORDER BY version")
            .fetch_all(&postgres.pool)
            .await
            .unwrap();
    assert_eq!(versions, [1, 2, 3, 4, 5, 6]);
    drop((registry, lock));
    let (registry, next_lineage, next_initial, _lock) =
        open(&path, selected(), roots).await.unwrap();
    assert_eq!((next_lineage, next_initial), (lineage, initial));
    assert_eq!(
        registry.location(initial).await.unwrap().name,
        original.name
    );
    assert!(registry.open(initial).await.is_ok());
    assert!(!path.join("catalog.sqlite3").exists());
}

#[test]
fn invalid_or_shared_storage_opt_ins_are_refused_before_starting() {
    let projects = Database::postgres("postgres://projects@db/projects".into()).unwrap();
    for invalid in ["sqlite:///catalog.sqlite3", "postgres://"] {
        assert!(matches!(
            Catalog::select(Ok(invalid.into()), &projects),
            Err(Error::CatalogUrl)
        ));
    }
    assert!(matches!(
        Catalog::select(Ok("postgres://[".into()), &projects),
        Err(Error::ParseCatalogUrl(url::ParseError::InvalidIpv6Address))
    ));
    assert!(matches!(
        Catalog::select(
            Ok("postgres://db/storage?sslmode=unknown".into()),
            &projects
        ),
        Err(Error::CatalogOptions(sqlx::Error::Configuration(_)))
    ));
    assert!(matches!(
        Catalog::select(
            Ok("postgresql://storage@db:5432/projects".into()),
            &projects
        ),
        Err(Error::SharedDatabase)
    ));
}

#[tokio::test]
async fn a_replaced_local_root_is_not_adopted_on_restart() {
    let (_temp, path, roots) = fixture();
    let (registry, lineage, initial, lock) =
        open(&path, Catalog::Sqlite, roots.clone()).await.unwrap();
    drop((registry, lock));
    let root = path.join("library");
    std::fs::rename(&root, path.join("prior")).unwrap();
    std::fs::create_dir(&root).unwrap();
    let (registry, restarted_lineage, restarted_initial, _lock) =
        open(&path, Catalog::Sqlite, roots).await.unwrap();
    assert_eq!((restarted_lineage, restarted_initial), (lineage, initial));
    assert!(matches!(
        registry.open(initial).await,
        Err(RegistryError::WrongRoot(_))
    ));
    assert_eq!(root.read_dir().unwrap().count(), 0);
}

#[tokio::test]
async fn an_existing_install_refuses_an_unreadable_catalog_binding_until_repaired() {
    let (_temp, path, roots) = fixture();
    let (registry, lineage, initial, lock) =
        open(&path, Catalog::Sqlite, roots.clone()).await.unwrap();
    let original = registry.location(initial).await.unwrap();
    drop((registry, lock));

    let mut catalog = SqliteConnection::connect_with(
        &SqliteConnectOptions::new().filename(path.join("catalog.sqlite3")),
    )
    .await
    .unwrap();
    // Simulate a damaged schema without changing the migration history or the saved binding.
    sqlx::query("ALTER TABLE storage_locations RENAME TO displaced_locations")
        .execute(&mut catalog)
        .await
        .unwrap();
    assert!(matches!(
        open(&path, Catalog::Sqlite, roots.clone()).await,
        Err(Error::Local(RegistryError::Database(
            sqlx::Error::Database(_)
        )))
    ));
    sqlx::query("ALTER TABLE displaced_locations RENAME TO storage_locations")
        .execute(&mut catalog)
        .await
        .unwrap();
    catalog.close().await.unwrap();

    let (registry, after_lineage, after_initial, _lock) =
        open(&path, Catalog::Sqlite, roots).await.unwrap();
    assert_eq!((after_lineage, after_initial), (lineage, initial));
    let restored = registry.location(initial).await.unwrap();
    assert_eq!(
        (restored.name, restored.revision),
        (original.name, original.revision)
    );
}

#[tokio::test]
async fn storage_refuses_to_create_a_catalog_in_a_directory_open_to_other_users() {
    let (_temp, path, _) = fixture();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o750)).unwrap();
    assert!(matches!(
        configured(&path, Catalog::Sqlite, None, |_| None).await,
        Err(Error::DataDirectory(error)) if error.kind() == io::ErrorKind::PermissionDenied
    ));
    assert!(!path.join("catalog.sqlite3").exists());
}

#[tokio::test]
async fn a_missing_configured_s3_mount_refuses_startup_instead_of_running_local_only() {
    let (_temp, path, _) = fixture();
    let missing_mount = path.join("not-mounted");
    assert!(matches!(
        configured(&path, Catalog::Sqlite, Some(missing_mount), |_| None).await,
        Err(Error::S3(s3::Error::Read(error))) if error.kind() == io::ErrorKind::NotFound
    ));
    assert!(!path.join("catalog.sqlite3").exists());
}

#[tokio::test]
async fn fresh_start_refuses_nonempty_roots_and_private_catalog_overlap() {
    let (_temp, path, _) = fixture();
    let existing = path.join("library/existing-prism3d-file");
    std::fs::write(&existing, b"old Library data").unwrap();
    assert!(matches!(
        configured(&path, Catalog::Sqlite, None, |_| None).await,
        Err(Error::Local(RegistryError::Conflict))
    ));
    assert_eq!(std::fs::read(existing).unwrap(), b"old Library data");
    let input = serde_json::json!({"Accidental exposure": path}).to_string();
    assert!(matches!(
        configured(&path, Catalog::Sqlite, None, |name| {
            (name == "PROJECT_STORAGE_ROOTS").then(|| input.clone())
        })
        .await,
        Err(Error::Projects(_))
    ));
}

#[tokio::test]
async fn fresh_projects_downloads_the_same_original_after_storage_restarts_without_s3() {
    let (_temp, path, _) = fixture();
    let (database, _server) = owner_database(&path).await;
    let profile = Uuid::new_v4().to_string();
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(20))
        .build()
        .unwrap();
    let original = include_bytes!("../../../../../e2e/fixtures/inbox/hook.3mf");
    let (base, stop, served, lock) = serve(&database, &path, None).await;
    let form = Form::new()
        .text("import_id", Uuid::new_v4().to_string())
        .text("title", "Fresh library")
        .text(
            "source_url",
            "https://www.printables.com/model/123-desk-bracket",
        )
        .part(
            "file",
            Part::bytes(original.as_slice()).file_name("hook.3mf"),
        );
    let response = client
        .post(format!("{base}/api/projects/library"))
        .header("X-Prism3D-Profile", &profile)
        .header("X-Prism3D-Upload", "1")
        .multipart(form)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), reqwest::StatusCode::CREATED);
    let record: Value = response.json().await.unwrap();
    assert_eq!(record["location_name"], "Workshop Library");
    let project = record["id"].as_str().unwrap();
    let revision = record["revision_id"].as_str().unwrap();
    stop.send(()).unwrap();
    served.await.unwrap().unwrap();
    drop(lock);

    let (base, stop, served, _lock) = serve(&database, &path, None).await;
    let response = client
        .get(format!(
            "{base}/api/projects/library/{project}/revisions/{revision}/original"
        ))
        .header("X-Prism3D-Profile", profile)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), reqwest::StatusCode::OK);
    assert_eq!(response.bytes().await.unwrap().as_ref(), original);
    stop.send(()).unwrap();
    served.await.unwrap().unwrap();
}

#[tokio::test]
async fn projects_settings_enrolls_a_mounted_s3_slot_and_reopens_it_after_release_restart() {
    let (_temp, path, _) = fixture();
    let (database, _server) = owner_database(&path).await;
    let bucket = DisposableBucket::start().await;
    let mount = tempfile::tempdir().unwrap();
    let slots = mount.path().canonicalize().unwrap();
    let address =
        json!({"endpoint": bucket.endpoint, "region": "us-east-1", "bucket": bucket.name});
    let mut slot = address.clone();
    slot["maximum_bytes"] = json!(1_048_576);
    slot["bucket_replacement_excluded"] = json!(true);
    slot["transport"] = json!("trusted_private_http");
    tokio::fs::write(
        slots.join("slots.json"),
        json!({"archive-1": slot}).to_string(),
    )
    .await
    .unwrap();
    let key = format!("{}{}\n", Uuid::new_v4().simple(), Uuid::new_v4().simple());
    tokio::fs::write(slots.join("key"), key).await.unwrap();

    let profile = Uuid::new_v4().to_string();
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(20))
        .build()
        .unwrap();
    let (base, stop, served, lock) = serve(&database, &path, Some(slots.clone())).await;
    let url = format!("{base}/api/projects/storage/settings");
    let initial = storage_settings(client.get(&url), &profile).await;
    assert_eq!(initial["can_add_s3"], true);
    assert_eq!(initial["locations"].as_array().unwrap().len(), 1);
    assert_eq!(initial["locations"][0]["is_default"], true);

    let mut enroll = address.clone();
    enroll["action"] = json!("add_s3");
    enroll["revision"] = initial["revision"].clone();
    enroll["name"] = json!("Archive");
    enroll["access_key_id"] = json!(bucket.access);
    enroll["secret_access_key"] = json!(bucket.secret);
    let saved = storage_settings(client.put(&url).json(&enroll), &profile).await;
    let locations = saved["locations"].as_array().unwrap();
    assert_eq!(locations.len(), 2);
    assert!(
        locations
            .iter()
            .any(|location| location == &initial["locations"][0])
    );
    let remote = locations
        .iter()
        .find(|location| location["name"] == "Archive")
        .unwrap();
    assert_eq!(remote["kind"], "external");
    assert_eq!(remote["external"], address);
    assert_eq!(remote["is_default"], false);
    assert_eq!(remote["available"], true);
    stop.send(()).unwrap();
    served.await.unwrap().unwrap();
    drop(lock);

    let (base, stop, served, _lock) = serve(&database, &path, Some(slots)).await;
    let reopened = storage_settings(
        client.get(format!("{base}/api/projects/storage/settings")),
        &profile,
    )
    .await;
    assert_eq!(reopened, saved);
    stop.send(()).unwrap();
    served.await.unwrap().unwrap();
}

async fn storage_settings(request: reqwest::RequestBuilder, profile: &str) -> Value {
    let response = request
        .header("X-Prism3D-Profile", profile)
        .header("X-Prism3D-Role", "admin")
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), reqwest::StatusCode::OK);
    response.json().await.unwrap()
}

async fn owner_database(path: &Path) -> (Database, Option<test_support::Postgres>) {
    match std::env::var("PROJECTS_TEST_ENGINE")
        .unwrap_or_else(|_| "postgres".into())
        .as_str()
    {
        "sqlite" => (Database::Sqlite(path.join("projects.sqlite3")), None),
        "postgres" => {
            let postgres = test_support::postgres().await;
            (Database::Postgres(postgres.url.clone()), Some(postgres))
        }
        engine => panic!("unknown PROJECTS_TEST_ENGINE: {engine}"),
    }
}

async fn serve(
    database: &Database,
    path: &Path,
    slots: Option<PathBuf>,
) -> (
    String,
    tokio::sync::oneshot::Sender<()>,
    tokio::task::JoinHandle<io::Result<()>>,
    File,
) {
    let (config, lock) = configured(path, Catalog::Sqlite, slots, |_| None)
        .await
        .unwrap();
    let (listener, router, _) =
        project_service::start_database(database, "127.0.0.1:0".parse().unwrap(), config)
            .await
            .unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let (stop, stopping) = tokio::sync::oneshot::channel();
    let served = tokio::spawn(async move {
        axum::serve(listener, router)
            .with_graceful_shutdown(async {
                let _ = stopping.await;
            })
            .await
    });
    (base, stop, served, lock)
}

struct DisposableBucket {
    _container: ContainerAsync<GenericImage>,
    endpoint: String,
    name: String,
    access: String,
    secret: String,
}

impl DisposableBucket {
    async fn start() -> Self {
        let access = Uuid::new_v4().simple().to_string();
        let secret = Uuid::new_v4().simple().to_string();
        let container = GenericImage::new(
            "rustfs/rustfs",
            "1.0.7@sha256:69bd3c4d8d79b74723bfd68c9fbd9085155d4d4b44a5a136d87502f3075cc68c",
        )
        .with_exposed_port(9000.tcp())
        .with_wait_for(WaitFor::http(
            HttpWaitStrategy::new("/health/ready")
                .with_port(9000.tcp())
                .with_expected_status_code(200_u16),
        ))
        .with_env_var("RUSTFS_ACCESS_KEY", &access)
        .with_env_var("RUSTFS_SECRET_KEY", &secret)
        .start()
        .await
        .expect("start disposable RustFS");
        let port = container.get_host_port_ipv4(9000).await.unwrap();
        let endpoint = format!("http://127.0.0.1:{port}");
        let client = aws_sdk_s3::Client::from_conf(
            aws_sdk_s3::Config::builder()
                .behavior_version(BehaviorVersion::latest())
                .region(Region::new("us-east-1"))
                .credentials_provider(Credentials::new(&access, &secret, None, None, "fixture"))
                .endpoint_url(&endpoint)
                .force_path_style(true)
                .build(),
        );
        let name = format!("projects-release-{}", Uuid::new_v4().simple());
        client.create_bucket().bucket(&name).send().await.unwrap();
        Self {
            _container: container,
            endpoint,
            name,
            access,
            secret,
        }
    }
}
