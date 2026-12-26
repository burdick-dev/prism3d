use std::{path::Path, sync::Arc};

use prism3d_host::{
    HostPool, LocalIdentity,
    storage::{Mount, MountError, ingress_routes, local_routes},
};
use prism3d_identity::cookie::Way;
use reqwest::{RequestBuilder, header};
use serde_json::{Value, json};

use super::Server;
use crate::support::{
    PASSKEY, VERSION, close, database, fixture_query, host, member, session_headers,
};

const ADMIN: &str = "/api/storage/admin";

async fn local(pool: &HostPool, mount: Option<Mount>) -> Server {
    let identity = LocalIdentity::new(host(pool).await);
    member(pool, &[]).await;
    fixture_query!(
        execute,
        pool,
        "update profiles set workshop_role='admin',printer_ids=null"
    )
    .unwrap();
    Server::start(local_routes(Arc::new(identity), mount)).await
}

fn request(server: &Server, method: reqwest::Method) -> RequestBuilder {
    server
        .client
        .request(method, format!("{}{ADMIN}", server.origin))
        .headers(session_headers(Way::Passkey(PASSKEY), VERSION))
}

#[tokio::test]
async fn storage_never_uses_a_session_cookie_or_role_headers_on_the_supervisor_gate() {
    let server = Server::start(ingress_routes(None)).await;
    for method in [reqwest::Method::GET, reqwest::Method::PUT] {
        let response = request(&server, method)
            .header("x-prism3d-role", "admin")
            .header("x-prism3d-profile", crate::support::PROFILE.to_string())
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), 401);
    }
}

#[tokio::test]
async fn storage_with_no_local_volume_is_unavailable_only_after_checking_authority() {
    let db = database().await;
    let mount = Mount::standalone(None, |_| None).await.unwrap();
    let server = local(&db.pool, mount).await;
    let read = || request(&server, reqwest::Method::GET);
    assert_eq!(server.get(ADMIN).await.status(), 401);
    let stale = read().header("x-filament-if-profile", uuid::Uuid::nil().to_string());
    assert_eq!(stale.send().await.unwrap().status(), 401);
    let response = read().send().await.unwrap();
    assert_eq!(response.status(), 503);
    assert_eq!(
        response.json::<Value>().await.unwrap()["code"],
        "storage_unavailable"
    );
    close(&db.pool).await;
    assert_eq!(read().send().await.unwrap().status(), 503);
}

#[tokio::test]
async fn storage_refuses_non_json_oversized_and_owner_commands_without_echoing_secrets() {
    let db = database().await;
    let server = local(&db.pool, None).await;
    let edit = || request(&server, reqwest::Method::PUT);
    let payload = json!({"action":"project_default","key":"private-sentinel"});
    for (request, status) in [
        (edit().json(&payload), 422),
        (edit().body(payload.to_string()), 415),
        (
            edit().json(&json!({"action":"private-sentinel".repeat(1024)})),
            413,
        ),
        (
            edit()
                .header(header::CONTENT_TYPE, "application/json")
                .body("{"),
            400,
        ),
    ] {
        let response = request.send().await.unwrap();
        assert_eq!(response.status(), status);
        assert_eq!(
            response.headers()[header::CACHE_CONTROL],
            "private, no-store"
        );
        let body: Value = response.json().await.unwrap();
        assert_eq!(body, json!({"code":"invalid_storage_settings"}));
    }
}

#[tokio::test]
async fn storage_enrolls_only_the_operator_root_and_never_leaks_paths_or_s3_deployment_details() {
    let disk = tempfile::tempdir().unwrap();
    let path = disk.path().canonicalize().unwrap();
    let archive = path.join("private-nas");
    tokio::fs::write(path.join("key"), "ad".repeat(32))
        .await
        .unwrap();
    let slots = json!({"private-slot": {
        "endpoint":"https://storage.example", "region":"test", "bucket":"private-bucket",
        "maximum_bytes":8192, "bucket_replacement_excluded":true
    }});
    tokio::fs::write(path.join("slots.json"), slots.to_string())
        .await
        .unwrap();
    let lookup = |key: &str| match key {
        "PRISM3D_STORAGE_DIR" => Some(path.join("data")),
        "PRISM3D_STORAGE_ARCHIVE_DIR" => Some(archive.clone()),
        "PRISM3D_STORAGE_S3_DIR" => Some(path.clone()),
        _ => None,
    };
    let mount = Mount::standalone(None, lookup).await.unwrap();
    let db = database().await;
    let server = local(&db.pool, mount).await;
    let read = || async {
        request(&server, reqwest::Method::GET)
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap()
            .json::<Value>()
            .await
            .unwrap()
    };
    let view = read().await;
    assert_eq!(view["roots"], json!(["archive"]));
    assert_eq!(view["can_add_s3"], true);
    let response = view.to_string();
    assert!(!response.contains(path.to_str().unwrap())); // allow-text-assert: private operator path
    assert!(!response.contains("private-bucket")); // allow-text-assert: deployment-only slot name
    assert!(!response.contains(&"ad".repeat(32))); // allow-text-assert: S3 encryption key
    let edit = |root: &str| {
        request(&server, reqwest::Method::PUT)
            .json(&json!({"action":"add_filesystem","name":"Backup drive","root":root}))
            .send()
    };
    let refused = edit(archive.to_str().unwrap()).await.unwrap();
    assert_eq!(refused.status(), 422);
    assert_eq!(
        refused.json::<Value>().await.unwrap()["code"],
        "invalid_storage_settings"
    );
    let missing = edit("archive").await.unwrap();
    assert_eq!(missing.status(), 503);
    assert_eq!(
        missing.json::<Value>().await.unwrap()["code"],
        "storage_unavailable"
    );
    assert!(!archive.exists());
    tokio::fs::create_dir(&archive).await.unwrap();
    assert_eq!(edit("archive").await.unwrap().status(), 204);
    let updated = read().await;
    assert_eq!(updated["roots"], json!([]));
    let destinations = updated["locations"].as_array().unwrap();
    let named = destinations
        .iter()
        .find(|location| location["name"] == "Backup drive")
        .unwrap();
    assert_eq!(named["kind"], "mount");
    assert_eq!(named["health"], "available");
}

#[tokio::test]
async fn storage_refuses_an_unreadable_catalog_instead_of_bootstrapping_another_location() {
    let disk = tempfile::tempdir().unwrap();
    let folder = disk.path().canonicalize().unwrap().join("private");
    let lookup = |key: &str| (key == "PRISM3D_STORAGE_DIR").then(|| folder.clone());
    let original = Mount::standalone(None, lookup).await.unwrap().unwrap();
    let installation = original.installation;
    drop(original);
    let options =
        sqlx::sqlite::SqliteConnectOptions::new().filename(folder.join("catalog.sqlite3"));
    let catalog = sqlx::SqlitePool::connect_with(options).await.unwrap();
    sqlx::query("alter table storage_locations rename to offline_locations")
        .execute(&catalog)
        .await
        .unwrap();
    assert!(matches!(
        Mount::standalone(None, lookup).await,
        Err(MountError::Registry(
            prism3d_storage::registry::RegistryError::Database(_)
        ))
    ));
    sqlx::query("alter table offline_locations rename to storage_locations")
        .execute(&catalog)
        .await
        .unwrap();
    catalog.close().await;
    let restored = Mount::standalone(None, lookup).await.unwrap().unwrap();
    assert_eq!(restored.installation, installation);
    let enrolled = restored.registry.locations().enrolled().await.unwrap();
    assert_eq!(enrolled.len(), 1);
    assert_eq!(enrolled[0].id, installation.initial);
}

#[tokio::test]
async fn storage_rejects_relative_paths_missing_parent_volumes_and_symlinks_before_writing() {
    let disk = tempfile::tempdir().unwrap();
    let path = disk.path().canonicalize().unwrap();
    let open = |dir: &Path| {
        let dir = dir.to_owned();
        Mount::standalone(None, move |key| {
            (key == "PRISM3D_STORAGE_DIR").then(|| dir.clone())
        })
    };
    for dir in [
        Path::new("relative"),
        &path.join("child/../data"),
        Path::new("/"),
    ] {
        assert!(matches!(open(dir).await, Err(MountError::Directory)));
    }
    let absent = Mount::standalone(None, |key| {
        (key == "PRISM3D_STORAGE_ARCHIVE_DIR").then(|| path.join("extra"))
    });
    assert!(matches!(absent.await, Err(MountError::Directory)));
    let parent = path.join("absent");
    assert!(matches!(
        open(&parent.join("data")).await,
        Err(MountError::Custody(_))
    ));
    assert!(!parent.exists());
    let alias = path.join("alias");
    std::os::unix::fs::symlink(&path, &alias).unwrap();
    assert!(matches!(
        open(&alias.join("data")).await,
        Err(MountError::Custody(_))
    ));
    assert!(!path.join("data").exists());
    let mounted = open(&path.join("data")).await.unwrap().unwrap();
    assert!(matches!(
        open(&path.join("data")).await,
        Err(MountError::Custody(_))
    ));
    let installation = mounted.installation;
    drop(mounted);
    let reopened = open(&path.join("data")).await.unwrap().unwrap();
    assert_eq!(reopened.installation, installation);
}
