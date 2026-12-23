use super::*;
use reqwest::multipart::{Form, Part};
use serde_json::Value;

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
    let (registry, lineage, initial, lock) = open(&path, roots.clone()).await.unwrap();
    assert_eq!(
        registry.location(initial).await.unwrap().name,
        "Workshop Library"
    );
    assert!(registry.open(initial).await.is_ok());
    assert!(path.join("catalog.sqlite3").is_file());
    assert!(!path.join("library/catalog.sqlite3").exists());
    assert!(matches!(
        open(&path, roots.clone()).await,
        Err(Error::AlreadyRunning)
    ));
    drop((registry, lock));
    let (registry, restarted_lineage, restarted_initial, _lock) = open(&path, roots).await.unwrap();
    assert_eq!((restarted_lineage, restarted_initial), (lineage, initial));
    assert!(registry.open(initial).await.is_ok());
}

#[tokio::test]
async fn a_replaced_local_root_is_not_adopted_on_restart() {
    let (_temp, path, roots) = fixture();
    let (registry, lineage, initial, lock) = open(&path, roots.clone()).await.unwrap();
    drop((registry, lock));
    let root = path.join("library");
    std::fs::rename(&root, path.join("prior")).unwrap();
    std::fs::create_dir(&root).unwrap();
    let (registry, restarted_lineage, restarted_initial, _lock) = open(&path, roots).await.unwrap();
    assert_eq!((restarted_lineage, restarted_initial), (lineage, initial));
    assert!(matches!(
        registry.open(initial).await,
        Err(RegistryError::WrongRoot(_))
    ));
    assert_eq!(root.read_dir().unwrap().count(), 0);
}

#[tokio::test]
async fn fresh_start_refuses_nonempty_roots_and_private_catalog_overlap() {
    let (_temp, path, _) = fixture();
    let existing = path.join("library/existing-prism3d-file");
    std::fs::write(&existing, b"old Library data").unwrap();
    assert!(matches!(
        configured(&path, None, |_| None).await,
        Err(Error::Local(RegistryError::Conflict))
    ));
    assert_eq!(std::fs::read(existing).unwrap(), b"old Library data");
    let input = serde_json::json!({"Accidental exposure": path}).to_string();
    assert!(matches!(
        configured(&path, None, |name| {
            (name == "PROJECT_STORAGE_ROOTS").then(|| input.clone())
        })
        .await,
        Err(Error::Projects(_))
    ));
}

#[tokio::test]
async fn fresh_projects_downloads_the_same_original_after_storage_restarts_without_s3() {
    let (_temp, path, _) = fixture();
    let postgres = test_support::postgres().await;
    let profile = Uuid::new_v4().to_string();
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(20))
        .build()
        .unwrap();
    let original = include_bytes!("../../../../../e2e/fixtures/inbox/hook.3mf");
    let (base, stop, served, lock) = serve(&postgres.url, &path).await;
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

    let (base, stop, served, _lock) = serve(&postgres.url, &path).await;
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

async fn serve(
    database: &str,
    path: &Path,
) -> (
    String,
    tokio::sync::oneshot::Sender<()>,
    tokio::task::JoinHandle<io::Result<()>>,
    File,
) {
    let (config, lock) = configured(path, None, |_| None).await.unwrap();
    let (listener, router, _) =
        project_service::start_with_staging(database, "127.0.0.1:0".parse().unwrap(), config)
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
