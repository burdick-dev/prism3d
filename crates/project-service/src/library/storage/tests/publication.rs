use std::io::{Seek, Write};
use std::os::unix::fs::MetadataExt;

use axum::http::StatusCode;
use serde_json::json;
use sha2::{Digest, Sha256};
use tokio::fs;
use uuid::Uuid;

use super::{ApiError, Backend, entry_count, register, root, success};

mod inventory;
mod s3;

const DIR: &str = "Projects/Desk bracket [a2bc1234abcd]";
const PATH: &str = "Projects/Desk bracket [a2bc1234abcd]/Models/Café (2)/part~2.step";

async fn publish(backend: &Backend, path: &str, bytes: &[u8]) -> Result<(), ApiError> {
    let mut file = tempfile::tempfile().unwrap();
    file.write_all(bytes).unwrap();
    file.rewind().unwrap();
    let hash = hex::encode(Sha256::digest(bytes));
    backend
        .publish_working(path, file, bytes.len() as u64, &hash)
        .await
}

fn manifest(project: Uuid, generation: i64) -> Vec<u8> {
    json!({"project_id": project, "generation": generation, "files": []})
        .to_string()
        .into_bytes()
}

async fn save(backend: &Backend, project: Uuid, generation: i64) -> Result<(), ApiError> {
    backend
        .publish_manifest(DIR, manifest(project, generation), project, generation)
        .await
}

fn conflict(result: Result<(), ApiError>) {
    assert_eq!(result.unwrap_err().0, StatusCode::CONFLICT);
}

#[tokio::test]
async fn working_files_are_plain_and_neither_retries_nor_collisions_replace_them() {
    let dir = root().await;
    let backend = register(&dir).await;
    let path = dir.path().join(PATH);
    success(publish(&backend, PATH, b"first").await);
    let inode = fs::metadata(&path).await.unwrap().ino();
    success(publish(&backend, PATH, b"first").await);
    conflict(publish(&backend, PATH, b"other").await);
    conflict(publish(&backend, PATH, b"shorter").await);
    assert_eq!(fs::metadata(&path).await.unwrap().ino(), inode);
    assert_eq!(fs::read(&path).await.unwrap(), b"first");
    assert_eq!(entry_count(path.parent().unwrap()).await, 1);
    assert_eq!(entry_count(dir.path()).await, 2);
}

#[tokio::test]
async fn native_working_copy_can_exceed_the_archive_spool_budget() {
    let dir = root().await;
    let backend = register(&dir).await;
    let file = tempfile::tempfile().unwrap();
    let size = 600 * 1024 * 1024;
    file.set_len(size).unwrap();
    // SHA-256 of 600 MiB of zeros.
    let digest = "987523e7780392e283b404990c4e84e580bc75c451138b0c86c4f81c296eeebe";
    success(backend.publish_working(PATH, file, size, digest).await);
    assert_eq!(
        fs::metadata(dir.path().join(PATH)).await.unwrap().len(),
        size
    );
}

#[tokio::test]
async fn racing_working_files_leave_one_complete_winner() {
    let dir = root().await;
    let backend = register(&dir).await;
    let (one, two) = tokio::join!(
        publish(&backend, PATH, b"one"),
        publish(&backend, PATH, b"two"),
    );
    let winner = if one.is_ok() {
        conflict(two);
        b"one"
    } else {
        conflict(one);
        success(two);
        b"two"
    };
    assert_eq!(fs::read(dir.path().join(PATH)).await.unwrap(), winner);
}

#[tokio::test]
async fn both_operations_recheck_the_marker_before_making_any_directories() {
    let dir = root().await;
    let backend = register(&dir).await;
    fs::remove_file(dir.path().join(".prism3d-projects"))
        .await
        .unwrap();
    assert_eq!(
        publish(&backend, PATH, b"data").await.unwrap_err().0,
        StatusCode::SERVICE_UNAVAILABLE
    );
    assert_eq!(
        save(&backend, Uuid::new_v4(), 1).await.unwrap_err().0,
        StatusCode::SERVICE_UNAVAILABLE
    );
    assert_eq!(entry_count(dir.path()).await, 0);
}

#[tokio::test]
async fn invalid_paths_never_create_any_directories() {
    let dir = root().await;
    let backend = register(&dir).await;
    for path in [
        "parts/sha256/outside",
        "Projects/No suffix/file",
        "Projects/ [a2bc1234abcd]/file",
        "Projects/Test [a2bc1234abcg]/file",
        "/Projects/Test [a2bc1234abcd]/file",
        DIR,
        &format!("{DIR}/"),
        &format!("{DIR}/Project.JSON"),
        &format!("{DIR}/project.json/file"),
        &format!("{DIR}/./file"),
        &format!("{DIR}/../file"),
        &format!("{DIR}//file"),
        &format!("{DIR}/dir\\file"),
        &format!("{DIR}/C:file"),
        &format!("{DIR}/file\n"),
        &format!("{DIR}/file\0"),
        &format!("{DIR}/{}", "é".repeat(128)),
        &format!("{DIR}/{}file", "a/".repeat(512)),
    ] {
        assert!(publish(&backend, path, b"data").await.is_err(), "{path}");
    }
    let id = Uuid::new_v4();
    for path in ["Projects", "parts/sha256", PATH, &format!("{DIR}/")] {
        assert!(
            backend
                .publish_manifest(path, manifest(id, 1), id, 1)
                .await
                .is_err()
        );
    }
    assert_eq!(entry_count(dir.path()).await, 1);
}

#[tokio::test]
async fn substituted_parent_directories_are_not_followed() {
    let dir = root().await;
    let backend = register(&dir).await;
    let project = Uuid::new_v4();
    let outside = root().await;
    let projects = dir.path().join("Projects");
    fs::symlink(outside.path(), &projects).await.unwrap();
    conflict(save(&backend, project, 1).await);
    conflict(publish(&backend, PATH, b"data").await);
    assert_eq!(entry_count(outside.path()).await, 0);
    fs::remove_file(projects).await.unwrap();

    let models = dir.path().join(DIR).join("Models");
    fs::create_dir_all(models.parent().unwrap()).await.unwrap();
    fs::symlink(outside.path(), &models).await.unwrap();
    conflict(publish(&backend, PATH, b"data").await);
    assert_eq!(entry_count(outside.path()).await, 0);
}

#[tokio::test]
async fn linked_working_files_and_manifests_are_not_followed_or_replaced() {
    let dir = root().await;
    let backend = register(&dir).await;
    let project = Uuid::new_v4();
    let outside = root().await;
    let path = dir.path().join(PATH);
    fs::create_dir_all(path.parent().unwrap()).await.unwrap();
    let external = outside.path().join("original");
    let original = manifest(project, 1);
    fs::write(&external, &original).await.unwrap();
    let metadata = dir.path().join(DIR).join("project.json");
    fs::symlink(&external, &path).await.unwrap();
    fs::symlink(&external, &metadata).await.unwrap();
    conflict(publish(&backend, PATH, &original).await);
    conflict(save(&backend, project, 2).await);
    replace_symlink_with_hard_link(&path, &external).await;
    replace_symlink_with_hard_link(&metadata, &external).await;
    conflict(publish(&backend, PATH, &original).await);
    conflict(save(&backend, project, 2).await);
    assert_eq!(fs::read(&external).await.unwrap(), original);
}

async fn replace_symlink_with_hard_link(link: &std::path::Path, target: &std::path::Path) {
    assert_eq!(fs::read_link(link).await.unwrap(), target);
    fs::remove_file(link).await.unwrap();
    fs::hard_link(target, link).await.unwrap();
}

#[tokio::test]
async fn an_occupied_directory_or_leaf_is_a_collision_not_a_failed_mount() {
    let dir = root().await;
    let backend = register(&dir).await;
    let path = dir.path().join(PATH);
    fs::create_dir_all(&path).await.unwrap();
    conflict(publish(&backend, PATH, b"data").await);
    fs::remove_dir(&path).await.unwrap();
    fs::write(&path, b"occupied").await.unwrap();
    conflict(publish(&backend, &format!("{PATH}/child"), b"data").await);
    assert_eq!(fs::read(path).await.unwrap(), b"occupied");
}

#[tokio::test]
async fn project_json_retries_preserve_the_inode_and_advances_replace_it_atomically() {
    let dir = root().await;
    let backend = register(&dir).await;
    let id = Uuid::new_v4();
    let metadata = dir.path().join(DIR).join("project.json");
    success(save(&backend, id, 1).await);
    let inode = fs::metadata(&metadata).await.unwrap().ino();
    success(save(&backend, id, 1).await);
    assert_eq!(fs::metadata(&metadata).await.unwrap().ino(), inode);
    success(save(&backend, id, 2).await);
    assert_ne!(fs::metadata(&metadata).await.unwrap().ino(), inode);
    conflict(save(&backend, id, 1).await);
    conflict(save(&backend, Uuid::new_v4(), 3).await);
    let changed = json!({"project_id":id,"generation":2,"files":[1]}).to_string();
    conflict(
        backend
            .publish_manifest(DIR, changed.into_bytes(), id, 2)
            .await,
    );
    assert_eq!(fs::read(&metadata).await.unwrap(), manifest(id, 2));
    assert_eq!(entry_count(metadata.parent().unwrap()).await, 1);
}

#[tokio::test]
async fn invalid_or_oversized_metadata_is_neither_published_nor_replaced() {
    let dir = root().await;
    let backend = register(&dir).await;
    let id = Uuid::new_v4();
    let mut oversized = manifest(id, 1);
    oversized.resize(4 * 1024 * 1024 + 1, b' ');
    let metadata = dir.path().join(DIR).join("project.json");
    for bytes in [
        manifest(Uuid::new_v4(), 1),
        manifest(id, 2),
        oversized.clone(),
        b"[]".to_vec(),
    ] {
        assert!(backend.publish_manifest(DIR, bytes, id, 1).await.is_err());
    }
    assert!(!fs::try_exists(&metadata).await.unwrap());
    fs::create_dir_all(metadata.parent().unwrap())
        .await
        .unwrap();
    let unchanged = async |bytes: &[u8]| {
        fs::write(&metadata, bytes).await.unwrap();
        conflict(save(&backend, id, 2).await);
        assert_eq!(fs::read(&metadata).await.unwrap(), bytes);
    };
    unchanged(b"{}").await;
    unchanged(&oversized).await;
}
