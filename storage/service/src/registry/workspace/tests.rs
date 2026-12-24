use std::fs;
use std::io::{ErrorKind, Write};
use std::os::unix::fs::{MetadataExt, symlink};
use std::path::Path;
use std::sync::Arc;

use prism3d_contracts::storage::objects_v1::{LocationId, StorageError};
use rustix::fs::FileType;
use sqlx::SqlitePool;
use tempfile::tempdir;
use uuid::Uuid;

use crate::registry::{
    LocalRegistry, LocalWorkspace, OpenWorkspaceError, Workspace, WorkspaceMode,
};
use crate::{OpenRootError, RootMarkerId};

async fn registered(root: &Path) -> (SqlitePool, Arc<LocalRegistry>, LocationId) {
    let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();
    let registry = Arc::new(
        LocalRegistry::sqlite(pool.clone(), [("workshop".into(), root.to_owned())].into())
            .await
            .unwrap(),
    );
    let id = registry.register("workshop", "Native").await.unwrap().id;
    (pool, registry, id)
}

async fn workspace(root: &Path) -> LocalWorkspace {
    let (_, registry, id) = registered(root).await;
    match registry.projects_workspace().at(id).await.unwrap() {
        Workspace::Local(workspace) => workspace,
        Workspace::Remote(_) => panic!("registered a local directory"),
    }
}

#[tokio::test]
async fn an_unenrolled_workspace_id_does_not_fall_back_to_an_enrolled_root() {
    let temp = tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let (_, registry, _) = registered(&root).await;
    let reserved = registry.installation().await.unwrap().initial;

    assert_eq!(
        registry.projects_workspace().at(reserved).await.err(),
        Some(StorageError::Missing)
    );
}

#[tokio::test]
async fn a_saved_workspace_requires_its_exact_deployment_root_key() {
    let temp = tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let (pool, _, saved) = registered(&root).await;
    let reconfigured = Arc::new(
        LocalRegistry::sqlite(pool, [("another-key".into(), root)].into())
            .await
            .unwrap(),
    );

    assert_eq!(
        reconfigured.projects_workspace().at(saved).await.err(),
        Some(StorageError::Unavailable)
    );
}

#[tokio::test]
async fn an_unreachable_workspace_catalog_is_not_a_missing_binding() {
    let temp = tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let (pool, registry, saved) = registered(&root).await;
    pool.close().await;

    assert_eq!(
        registry.projects_workspace().at(saved).await.err(),
        Some(StorageError::Uncertain)
    );
}

#[tokio::test]
async fn a_registered_workspace_never_follows_a_symlink_or_finds_the_wrong_root() {
    let temp = tempdir().unwrap();
    let base = temp.path().canonicalize().unwrap();
    let root = base.join("storage");
    let other = base.join("other");
    fs::create_dir(&root).unwrap();
    fs::create_dir(&other).unwrap();
    let workspace = workspace(&root).await;

    symlink(&other, root.join("Projects")).unwrap();
    assert!(matches!(
        workspace.open(WorkspaceMode::Create),
        Err(OpenWorkspaceError::Directory(_))
    ));
    assert_eq!(fs::read_dir(&other).unwrap().count(), 0);

    // A valid marker for a different registered location is not authority to use it.
    let replacement = self::workspace(&other).await;
    fs::rename(&root, base.join("offline")).unwrap();
    fs::rename(&other, &root).unwrap();
    assert!(matches!(
        workspace.open(WorkspaceMode::Create),
        Err(OpenWorkspaceError::Root(OpenRootError::WrongRoot(_)))
    ));
    assert!(!root.join("Projects").exists());
    assert!(matches!(
        replacement.open(WorkspaceMode::Existing),
        Err(OpenWorkspaceError::Root(OpenRootError::Unavailable(error)))
            if error.kind() == ErrorKind::NotFound
    ));
}

#[tokio::test]
async fn scans_do_not_create_a_workspace_or_missing_project_directory() {
    let temp = tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let workspace = workspace(&root).await;

    assert!(matches!(
        workspace.open(WorkspaceMode::Existing),
        Err(OpenWorkspaceError::Directory(error)) if error.kind() == ErrorKind::NotFound
    ));
    let native_path = root.join("Projects");
    assert_eq!(
        fs::symlink_metadata(&native_path).unwrap_err().kind(),
        ErrorKind::NotFound
    );
    fs::create_dir(&native_path).unwrap();
    fs::create_dir(native_path.join("knob [abcd1234abcd]")).unwrap();
    let native = workspace.open(WorkspaceMode::Existing).unwrap();

    assert_eq!(
        native
            .child("missing", WorkspaceMode::Existing)
            .err()
            .unwrap()
            .kind(),
        ErrorKind::NotFound
    );
    let names = native
        .names()
        .unwrap()
        .collect::<std::io::Result<Vec<_>>>()
        .unwrap();
    assert_eq!(names, ["knob [abcd1234abcd]"]);
}

#[tokio::test]
async fn a_removed_directory_handle_cannot_create_in_its_replacement() {
    let temp = tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let workspace = workspace(&root).await;
    let pinned = workspace.open(WorkspaceMode::Create).unwrap();
    let native_path = root.join("Projects");
    fs::remove_dir(&native_path).unwrap();
    fs::create_dir(&native_path).unwrap();

    assert_ne!(
        pinned.metadata().unwrap().st_ino,
        fs::metadata(&native_path).unwrap().ino()
    );
    assert_eq!(
        pinned
            .child("knob", WorkspaceMode::Create)
            .err()
            .unwrap()
            .kind(),
        ErrorKind::NotFound
    );
    assert_eq!(fs::read_dir(native_path).unwrap().count(), 0);
}

#[tokio::test]
async fn workspace_writers_can_acquire_the_lock_once_the_previous_handle_closes() {
    let temp = tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let workspace = workspace(&root).await;
    let writer = workspace.open(WorkspaceMode::Create).unwrap();
    let next = workspace.open(WorkspaceMode::Existing).unwrap();

    writer.try_lock().unwrap();
    assert_eq!(next.try_lock().unwrap_err().kind(), ErrorKind::WouldBlock);
    drop(writer);
    next.try_lock().unwrap();
}

#[test]
fn standalone_workspace_checks_the_legacy_marker_before_opening() {
    let temp = tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let id = Uuid::from_u128(1);
    let workspace = LocalWorkspace::standalone(root.clone(), RootMarkerId(id));
    fs::write(root.join(".prism3d-storage"), id.to_string()).unwrap();
    assert!(matches!(
        workspace.open(WorkspaceMode::Create),
        Err(OpenWorkspaceError::Root(OpenRootError::WrongRoot(_)))
    ));
    let native_path = root.join("Projects");
    assert!(!native_path.exists());

    fs::write(root.join(".prism3d-projects"), id.to_string()).unwrap();
    drop(workspace.open(WorkspaceMode::Create).unwrap());
    assert!(native_path.is_dir());
}

#[tokio::test]
async fn opaque_descendants_cannot_access_sibling_objects_or_linked_files() {
    let temp = tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let workspace = workspace(&root).await;
    let objects = root.join("objects");
    fs::create_dir(&objects).unwrap();
    let protected = objects.join("private");
    fs::write(&protected, b"managed bytes").unwrap();
    let native = workspace.open(WorkspaceMode::Create).unwrap();
    let project = native
        .child("part [abcd1234abcd]", WorkspaceMode::Create)
        .unwrap();
    let path = root.join("Projects/part [abcd1234abcd]");
    symlink(&objects, path.join("objects")).unwrap();
    fs::hard_link(&protected, path.join("linked")).unwrap();

    for name in ["..", "../../objects", "parts\\nested"] {
        assert_eq!(
            project
                .child(name, WorkspaceMode::Create)
                .err()
                .unwrap()
                .kind(),
            ErrorKind::InvalidInput
        );
    }
    assert_eq!(
        FileType::from_raw_mode(project.stat("objects").unwrap().st_mode),
        FileType::Symlink
    );
    assert!(project.child("objects", WorkspaceMode::Existing).is_err());
    assert_eq!(
        project.file("../../objects/private").unwrap_err().kind(),
        ErrorKind::InvalidInput
    );
    assert_eq!(
        project.file("linked").unwrap_err().kind(),
        ErrorKind::InvalidData
    );
    assert_eq!(
        project
            .publish_new("../../objects/new", |_| Ok(()))
            .unwrap_err()
            .kind(),
        ErrorKind::InvalidInput
    );
    assert!(
        project
            .publish_new("part.step", |out| out.write_all(b"native"))
            .unwrap()
    );
    assert!(
        !project
            .publish_new("part.step", |out| out.write_all(b"different"))
            .unwrap()
    );
    assert_eq!(fs::read(path.join("part.step")).unwrap(), b"native");
    assert_eq!(fs::read(protected).unwrap(), b"managed bytes");
    assert_eq!(fs::read_dir(objects).unwrap().count(), 1);
}
