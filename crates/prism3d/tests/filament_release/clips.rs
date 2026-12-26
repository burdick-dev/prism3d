use std::os::unix::fs::PermissionsExt;

use super::*;

pub(super) fn storage() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
    std::fs::create_dir(dir.path().join("clips")).unwrap();
    dir
}

pub(super) fn managed(folder: &Path, storage: &Path) -> Command {
    let mut command = standalone_machines_command(folder);
    command
        .env("PROJECTS_PROFILE", "without_projects")
        .env("PRISM3D_CLIP_STORAGE_DIR", storage.canonicalize().unwrap());
    command
}

#[tokio::test]
async fn offline_conversion_is_explicit_restartable_and_exclusive_with_the_shipped_runtime() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path();
    let disk = storage();
    let mut schema = standalone_machines_command(path);
    assert!(schema.arg("migrate").status().await.unwrap().success());
    let machines = open_existing_sqlite(&path.join(common::machines::SQLITE_FILE)).await;
    sqlx::raw_sql(
        "insert into jobs(id) values(randomblob(16));
         insert into timelapses(job_id, printer_id, printer_name, name, kind, state, video, duration)
         select id, randomblob(16), 'Test', 'History', 'layers', 'ready', x'01ff', 1.0 from jobs",
    ).execute(&machines).await.unwrap();
    let reserve = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = reserve.local_addr().unwrap();
    drop(reserve);
    let mut server = managed(path, disk.path());
    server.env("PRISM3D_BIND", addr.to_string());
    let mut child = server.spawn().unwrap();
    let health = format!("http://{addr}/health");
    let client = Client::builder().no_proxy().build().unwrap();
    wait_ready(&client, &mut child, &health).await;
    let mut convert = managed(path, disk.path());
    convert.arg("migrate-clips");
    assert!(!convert.status().await.unwrap().success());
    let bytes: Vec<u8> = sqlx::query_scalar("select video from timelapses")
        .fetch_one(&machines)
        .await
        .unwrap();
    assert_eq!(bytes, [1, 255]);
    stop(&mut child).await;
    convert.env("PRISM3D_CLIP_QUOTA_BYTES", "1");
    assert!(!convert.status().await.unwrap().success());
    let retained: Vec<u8> = sqlx::query_scalar("select video from timelapses")
        .fetch_one(&machines)
        .await
        .unwrap();
    assert_eq!(retained, bytes);
    convert.env("PRISM3D_CLIP_QUOTA_BYTES", "4096");
    for _ in 0..2 {
        assert!(convert.status().await.unwrap().success());
    }
    let linked: i64 = sqlx::query_scalar(
        "select count(*) from timelapses t join timelapse_media m on m.object_id=t.media_id
         where t.video is null and m.retirement=0 and m.bytes=2",
    )
    .fetch_one(&machines)
    .await
    .unwrap();
    assert_eq!(linked, 1);
    assert!(
        !standalone_machines_command(path)
            .status()
            .await
            .unwrap()
            .success()
    );
    assert!(
        !managed(path, storage().path())
            .status()
            .await
            .unwrap()
            .success()
    );
    let mut child = server.spawn().unwrap();
    wait_ready(&client, &mut child, &health).await;
    stop(&mut child).await;
}

#[tokio::test]
async fn archive_mapping_never_enrolls_or_creates_a_missing_destination() {
    let folder = tempfile::tempdir().unwrap();
    let disk = storage();
    let mut command = managed(folder.path(), disk.path());
    command.arg("migrate-clips");
    let root = disk.path().canonicalize().unwrap();
    for path in [Path::new("relative"), root.as_path(), &root.join("nested")] {
        command.env("PRISM3D_CLIP_ARCHIVE_DIR", path);
        assert!(!command.status().await.unwrap().success());
    }
    let archive = folder.path().canonicalize().unwrap().join("unmounted");
    command.env("PRISM3D_CLIP_ARCHIVE_DIR", &archive);
    for quota in ["", "-1", "9223372036854775808"] {
        command.env("PRISM3D_CLIP_QUOTA_BYTES", quota);
        assert!(!command.status().await.unwrap().success());
    }
    command.env_remove("PRISM3D_CLIP_QUOTA_BYTES");
    assert!(command.status().await.unwrap().success());
    assert!(!archive.exists());
    std::fs::create_dir(&archive).unwrap();
    assert!(command.status().await.unwrap().success());
    assert_eq!(std::fs::read_dir(archive).unwrap().count(), 0);
    command.env_remove("PRISM3D_CLIP_STORAGE_DIR");
    assert!(!command.status().await.unwrap().success());
}

#[tokio::test]
async fn transition_rejects_other_profiles_insecure_directories_and_substituted_catalogs() {
    let folder = tempfile::tempdir().unwrap();
    let disk = storage();
    let mut command = managed(folder.path(), disk.path());
    command
        .arg("migrate-clips")
        .env("PROJECTS_PROFILE", "with_projects");
    assert!(!command.status().await.unwrap().success());
    let catalog = disk.path().join("catalog.sqlite3");
    assert!(!catalog.exists());
    command.env("PROJECTS_PROFILE", "without_projects");
    std::fs::set_permissions(disk.path(), std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(!command.status().await.unwrap().success());
    std::fs::set_permissions(disk.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
    std::os::unix::fs::symlink(folder.path().join("other"), &catalog).unwrap();
    assert!(!command.status().await.unwrap().success());
    assert!(!folder.path().join("other").exists());
    command.env_remove("PRISM3D_CLIP_STORAGE_DIR");
    assert!(!command.status().await.unwrap().success());
}
