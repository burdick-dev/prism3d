use std::fs;
use std::io::{ErrorKind, Write};
use std::os::unix::fs::symlink;
use std::path::Path;

use sqlx::SqlitePool;
use tempfile::tempdir;

use super::*;
use crate::registry::{LocalWorkspace, OpenWorkspaceError, WorkspaceMode};

async fn workspace(root: &Path) -> LocalWorkspace {
    let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();
    let registry = Arc::new(
        LocalRegistry::sqlite(pool, [("workshop".into(), root.to_owned())].into())
            .await
            .unwrap(),
    );
    let location = registry.register("workshop", "Native").await.unwrap();
    match registry.projects_workspace().at(location.id).await.unwrap() {
        Workspace::Local(workspace) => workspace,
        Workspace::Remote(_) => panic!("registered a local directory"),
    }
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

    assert!(matches!(
        workspace.open(WorkspaceMode::Existing),
        Err(OpenWorkspaceError::Directory(error)) if error.kind() == ErrorKind::NotFound
    ));
    assert!(!root.join("Projects").exists());
    symlink(&other, root.join("Projects")).unwrap();
    assert!(matches!(
        workspace.open(WorkspaceMode::Create),
        Err(OpenWorkspaceError::Directory(_))
    ));
    assert_eq!(fs::read_dir(&other).unwrap().count(), 0);

    fs::rename(&root, base.join("offline")).unwrap();
    fs::create_dir(&root).unwrap();
    assert!(matches!(
        workspace.open(WorkspaceMode::Create),
        Err(OpenWorkspaceError::Root(crate::OpenRootError::WrongRoot(_)))
    ));
    assert!(!root.join("Projects").exists());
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

    for name in ["..", "../../objects", "objects"] {
        assert!(project.child(name, WorkspaceMode::Existing).is_err());
    }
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
