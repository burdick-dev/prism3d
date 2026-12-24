use super::lifecycle::{Case, age, discard, listed};
use super::*;
use project_service::retention::{Change, State};

async fn waiting(api: &Api) -> i64 {
    owner_sql!(
        api.pool(),
        sqlx::query_scalar("select count(*) from project_storage_cleanup"),
        fetch_one
    )
    .unwrap()
}

/// Bring every recorded check forward instead of waiting a day for it.
async fn make_due(api: &Api) {
    owner_sql!(
        api.pool(),
        sqlx::query("update project_storage_cleanup set due_at='2000-01-01T00:00:00.000000Z'",),
        execute
    )
    .unwrap();
}

fn plate() -> Vec<u8> {
    package(&[("Metadata/plate_1.gcode", TOOLPATH)])
}

async fn stage(api: &Api, owner: Uuid, location: Uuid, name: &str, bytes: &[u8]) -> Value {
    let form = selection(Uuid::new_v4(), location, name, bytes);
    response_json(send(api, owner, form).await, 201).await
}

#[tokio::test]
async fn an_expired_upload_loses_only_the_bytes_nothing_else_uses() {
    let case = Case::start().await;
    let (api, storage) = (&case.api, &case.storage);
    let other = Uuid::new_v4();
    let bytes = plate();
    // Another person's package contains the same toolpath as a part.
    let theirs = stage(api, other, case.location, FILE_NAME, &bytes).await;
    let all = object_keys(storage).await;
    assert!(all.contains(&blob_key(TOOLPATH)) && all.contains(&blob_key(&bytes)));
    assert_eq!(
        waiting(api).await,
        0,
        "finished uploads leave nothing to check"
    );

    discard(api, case.owner, case.id, true, 200).await;
    api.cleanup.pass().await;
    age(api, case.id, 167).await;
    api.cleanup.pass().await;
    assert_eq!(listed(api, case.owner).await[0]["state"], "discarded");
    age(api, case.id, 1).await;
    api.cleanup.pass().await;
    case.assert_removed().await;
    assert_eq!(object_keys(storage).await, all);
    check_original(api, other, &theirs, &bytes).await;

    age(api, uuid(&theirs["id"]), 720).await;
    api.cleanup.pass().await;
    assert!(object_keys(storage).await.is_empty());
    assert_eq!(waiting(api).await, 0);
    api.cleanup.pass().await;
    case.assert_removed().await;
    // The same file can be uploaded again as a new upload.
    let again = stage(api, other, case.location, FILE_NAME, &bytes).await;
    check_original(api, other, &again, &bytes).await;
}

#[tokio::test]
async fn a_held_file_keeps_its_bytes_and_a_late_print_cannot_revive_a_removed_one() {
    let case = Case::start().await;
    let (api, pool) = (&case.api, case.api.pool());
    let hold = case.hold();
    hold.acquire(pool).await.unwrap();
    age(api, case.id, 10_000).await;
    api.cleanup.pass().await;
    assert_eq!(object_keys(&case.storage).await, [blob_key(TOOLPATH)]);

    hold.apply(pool, Change::Cancel).await.unwrap();
    age(api, case.id, 720).await;
    api.cleanup.pass().await;
    assert!(object_keys(&case.storage).await.is_empty());
    assert_eq!(
        hold.apply(pool, Change::PrintRecorded).await.unwrap(),
        State::Printed
    );
    case.assert_removed().await;
}

#[tokio::test]
async fn a_failed_upload_is_kept_for_a_day_and_then_only_its_leftovers_go() {
    let case = Case::start().await;
    let (api, storage) = (&case.api, &case.storage);
    let bytes = plate();
    let key = blob_key(&bytes);
    overwrite_blob(storage, &key, ByteStream::from_static(b"damaged")).await;
    let form = selection(Uuid::new_v4(), case.location, FILE_NAME, &bytes);
    response_json(send(api, case.owner, form).await, 503).await;
    let left = object_keys(storage).await;
    assert!(left.len() > 2);
    let due = if api.pool().postgres().is_some() {
        "select ceil(extract(epoch from due_at-now())/3600)::integer from project_storage_cleanup"
    } else {
        "select cast((julianday(due_at)-julianday('now'))*24 + 0.999999 as integer)
         from project_storage_cleanup"
    };
    let hours: i32 = owner_sql!(api.pool(), sqlx::query_scalar(due), fetch_one).unwrap();
    assert_eq!(hours, 24);
    api.cleanup.pass().await;
    assert_eq!(object_keys(storage).await, left);

    make_due(api).await;
    api.cleanup.pass().await;
    // The finished upload shares its toolpath with a part of the failed one.
    assert_eq!(object_keys(storage).await, [blob_key(TOOLPATH)]);
    assert_eq!(waiting(api).await, 0);
}

#[tokio::test]
async fn cleanup_waits_for_a_writer_anywhere_the_bucket_might_be_shared() {
    let case = Case::start().await;
    let (api, pool) = (&case.api, case.api.pool());
    // The deployment's bucket can also be registered under another address.
    let alias = Uuid::new_v4();
    owner_sql!(
        pool,
        sqlx::query(
            "insert into project_storage_locations
             (id,name,kind,endpoint,bucket,region,credentials,bound_destination)
         values ($1,'Alias','external','https://s3.example','projects','us-east-1',$2,$3)",
        )
        .bind(alias)
        .bind(&[0u8][..])
        .bind(&[0xabu8; 32][..]),
        execute
    )
    .unwrap();
    age(api, case.id, 720).await;
    let postgres = pool.postgres().is_some();
    let start = if postgres { "BEGIN" } else { "BEGIN IMMEDIATE" };
    owner_sql!(pool, |native| {
        let mut writer = native.begin_with(start).await.unwrap();
        if postgres {
            sqlx::query("select id from project_storage_locations where id=$1 for key share")
                .bind(alias)
                .execute(&mut *writer)
                .await
                .unwrap();
        }
        api.cleanup.pass().await;
        assert_eq!(object_keys(&case.storage).await, [blob_key(TOOLPATH)]);
        // The writer saves the same bytes through the other address.
        sqlx::query(
            "insert into project_artifacts(profile_id,upload_id,location_id,kind,original,plates)
             select profile_id,$3,$2,kind,original,plates from project_artifacts where id=$1",
        )
        .bind(case.id)
        .bind(alias)
        .bind(Uuid::new_v4())
        .execute(&mut *writer)
        .await
        .unwrap();
        writer.commit().await.unwrap();
    });
    if !postgres {
        // A native SQLite writer deferred the entire first pass, not just
        // deletion. Check that its newly committed reference keeps the bytes.
        assert_eq!(waiting(api).await, 0);
        api.cleanup.pass().await;
        assert_eq!(object_keys(&case.storage).await, [blob_key(TOOLPATH)]);
    }
    // A third address could be registered with the same bytes meanwhile.
    owner_sql!(pool, |native| {
        let mut registering = native.begin().await.unwrap();
        sqlx::query(
            "insert into project_storage_locations(id,name,kind,root,root_id)
             values ($1,'New','filesystem','New',$2)",
        )
        .bind(Uuid::new_v4())
        .bind(Uuid::new_v4())
        .execute(&mut *registering)
        .await
        .unwrap();
        api.cleanup.pass().await;
        assert_eq!(waiting(api).await, 1);
        registering.rollback().await.unwrap();
    });
    api.cleanup.pass().await;
    assert_eq!(object_keys(&case.storage).await, [blob_key(TOOLPATH)]);
    // The alias could be a different bucket, so this copy is checked again.
    assert_eq!(waiting(api).await, 1);
    owner_sql!(
        pool,
        sqlx::query("update project_artifacts set location_id=null where location_id=$1")
            .bind(alias),
        execute
    )
    .unwrap();
    make_due(api).await;
    api.cleanup.pass().await;
    assert!(object_keys(&case.storage).await.is_empty());
    assert_eq!(waiting(api).await, 0);
}

#[tokio::test]
async fn a_busy_upload_or_a_database_failure_only_delays_cleanup() {
    let case = Case::start().await;
    let (api, pool) = (&case.api, case.api.pool());
    age(api, case.id, 720).await;
    let postgres = pool.postgres().is_some();
    let start = if postgres { "BEGIN" } else { "BEGIN IMMEDIATE" };
    owner_sql!(pool, |native| {
        let mut busy = native.begin_with(start).await.unwrap();
        if postgres {
            sqlx::query("select id from project_artifacts where id=$1 for update")
                .bind(case.id)
                .execute(&mut *busy)
                .await
                .unwrap();
        }
        api.cleanup.pass().await;
        busy.rollback().await.unwrap();
    });
    assert_eq!(object_keys(&case.storage).await, [blob_key(TOOLPATH)]);
    assert_eq!(waiting(api).await, 0);

    for (ddl, restored) in [
        (
            "alter table project_storage_cleanup rename to project_storage_away",
            false,
        ),
        (
            "alter table project_storage_away rename to project_storage_cleanup",
            true,
        ),
    ] {
        owner_sql!(pool, sqlx::query(ddl), execute).unwrap();
        api.cleanup.pass().await;
        assert_eq!(object_keys(&case.storage).await.is_empty(), restored);
    }
    case.assert_removed().await;
}

#[tokio::test]
async fn an_unreadable_record_keeps_everything_at_its_location() {
    let case = Case::start().await;
    let api = &case.api;
    let theirs = stage(api, Uuid::new_v4(), case.location, FILE_NAME, &plate()).await;
    owner_sql!(
        api.pool(),
        sqlx::query("update project_artifacts set manifest_sha256=$2 where id=$1")
            .bind(uuid(&theirs["id"]))
            .bind(&[0u8; 32][..]),
        execute
    )
    .unwrap();
    let all = object_keys(&case.storage).await;
    for id in [case.id, uuid(&theirs["id"])] {
        age(api, id, 720).await;
    }
    api.cleanup.pass().await;
    assert_eq!(object_keys(&case.storage).await, all);
    assert_eq!(waiting(api).await, 1);
    case.assert_removed().await;
}

#[tokio::test]
async fn nobody_can_register_a_bucket_or_stop_the_service_in_the_middle_of_a_deletion() {
    let storage = Rustfs::start().await;
    let (relay, task, deleting, resume) =
        settings::gated_rustfs_relay(storage.server.endpoint.clone(), reqwest::Method::DELETE)
            .await;
    let root = tempfile::tempdir().unwrap();
    let config =
        storage.config_with_roots(&relay, json!({"New":root.path().canonicalize().unwrap()}));
    let case = Case::start_on(storage, config).await;
    let (api, pool) = (&case.api, case.api.pool());
    age(api, case.id, 720).await;
    let cleanup = api.cleanup.clone();
    let (stop, stopping) = tokio::sync::oneshot::channel();
    let worker = tokio::spawn(cleanup.run(Duration::ZERO, stopping));
    tokio::time::timeout(Duration::from_secs(10), deleting.notified())
        .await
        .unwrap();
    drop(stop);
    if let Some(pool) = pool.postgres() {
        let register = sqlx::query(
            "insert into project_storage_locations(id,name,kind,root,root_id)
             values ($1,'New','filesystem','New',$2)",
        )
        .bind(Uuid::new_v4())
        .bind(Uuid::new_v4())
        .execute(pool);
        let (registered, ()) = tokio::join!(register, async {
            super::lifecycle::wait_for_lock(pool).await;
            assert!(!worker.is_finished());
            resume.notify_one();
        });
        registered.unwrap();
    } else {
        // Observe validation at the filesystem before releasing the gated
        // delete. The validated destination must not be published early.
        let current = settings::read(api, case.owner).await;
        let add = json!({
            "action":"add_filesystem","name":"New","root":"New","revision":current["revision"],
        });
        let marker = root.path().join(".prism3d-projects");
        let (saved, ()) = tokio::join!(settings::save(api, Some(case.owner), add, 200), async {
            tokio::time::timeout(Duration::from_secs(10), async {
                while !tokio::fs::try_exists(&marker).await.unwrap() {
                    tokio::task::yield_now().await;
                }
            })
            .await
            .expect("location validation should reach the new root");
            assert_eq!(
                settings::read(api, case.owner).await["revision"],
                current["revision"]
            );
            assert!(!worker.is_finished());
            resume.notify_one();
        });
        assert_ne!(saved["revision"], current["revision"]);
    }
    tokio::time::timeout(Duration::from_secs(10), worker)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(waiting(api).await, 0);
    task.abort();
}

#[tokio::test]
async fn cleanup_interrupted_while_deleting_finishes_on_the_next_pass() {
    let storage = Rustfs::start().await;
    let (relay, task, deleted, resume) =
        settings::gated_rustfs_relay(storage.server.endpoint.clone(), reqwest::Method::DELETE)
            .await;
    let config = storage.config_at(&relay);
    let case = Case::start_on(storage, config).await;
    let api = &case.api;
    age(api, case.id, 720).await;
    let cleanup = api.cleanup.clone();
    let pass = tokio::spawn(async move { cleanup.pass().await });
    tokio::time::timeout(Duration::from_secs(10), deleted.notified())
        .await
        .unwrap();
    // The service stops after the bucket acts but before it records that.
    pass.abort();
    assert!(pass.await.unwrap_err().is_cancelled());
    resume.notify_one();
    assert!(object_keys(&case.storage).await.is_empty());
    assert_eq!(waiting(api).await, 1);
    tokio::time::timeout(Duration::from_secs(10), async {
        while waiting(api).await > 0 {
            api.cleanup.pass().await;
        }
    })
    .await
    .unwrap();
    task.abort();
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[tokio::test]
async fn an_offline_folder_keeps_its_work_until_it_returns() {
    let storage = Rustfs::start().await;
    let case = moves::LibraryMove::start(&storage, &storage.server.endpoint).await;
    let (api, owner) = (&case.api, case.writer);
    let archive = uuid(&case.archive);
    let saved = stage(api, owner, archive, FILE_NAME, &plate()).await;
    let files = || {
        case.root
            .path()
            .read_dir()
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .filter(|name| name.len() == 64)
            .count()
    };
    assert!(files() > 1);
    age(api, uuid(&saved["id"]), 720).await;
    // An unmounted share leaves an empty folder without the identity marker.
    let marker = case.root.path().join(".prism3d-projects");
    let away = case.root.path().join("away");
    std::fs::rename(&marker, &away).unwrap();
    api.cleanup.pass().await;
    assert!(files() > 1);
    assert_eq!(waiting(api).await, 1);
    std::fs::rename(&away, &marker).unwrap();
    api.cleanup.pass().await;
    assert_eq!((files(), waiting(api).await), (0, 0));

    // Removing a location abandons its checks, never its files.
    owner_sql!(
        api.pool(),
        sqlx::query(
            "insert into project_storage_cleanup values ($1,$2,'[]','2000-01-01T00:00:00.000000Z')",
        )
        .bind(Uuid::new_v4())
        .bind(Uuid::new_v4()),
        execute
    )
    .unwrap();
    api.cleanup.pass().await;
    assert_eq!(waiting(api).await, 0);
}

#[tokio::test]
async fn every_kind_of_library_save_clears_its_own_check() {
    let storage = Rustfs::start().await;
    let case = revisions::Library::start(&storage).await;
    case.save(
        revisions::upload(Uuid::new_v4(), "notes.txt", b"notes", None),
        201,
    )
    .await;
    let location = local::location(&case.api, case.writer).await;
    let form = local::upload(Uuid::new_v4(), location, "clip.step", b"solid");
    response_json(local::send(&case.api, case.writer, form).await, 201).await;
    assert_eq!(waiting(&case.api).await, 0);
}
