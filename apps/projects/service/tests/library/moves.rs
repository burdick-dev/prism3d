use super::*;

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[path = "moves/managed.rs"]
pub(crate) mod managed;

pub(super) struct LibraryMove {
    pub(super) api: Api,
    pub(super) writer: Uuid,
    pub(super) project: Value,
    pub(super) archive: Value,
    pub(super) root: tempfile::TempDir,
}

impl LibraryMove {
    pub(super) async fn start(storage: &Rustfs, endpoint: &str) -> Self {
        let root = tempfile::tempdir().unwrap();
        let config = storage.config_with_roots(
            endpoint,
            json!({"Archive":root.path().canonicalize().unwrap()}),
        );
        let api = Api::start(config).await;
        let writer = Uuid::new_v4();
        let upload = form(Uuid::new_v4(), "Desk bracket", SOURCE, fixture());
        let project = response_json(api.import(writer, upload).await, 201).await;
        let settings = settings::read(&api, writer).await;
        let updated = settings::save(
            &api,
            Some(writer),
            json!({
                "action":"add_filesystem", "name":"Archive", "root":"Archive",
                "revision":settings["revision"]
            }),
            200,
        )
        .await;
        let archive = updated["locations"]
            .as_array()
            .unwrap()
            .iter()
            .find(|location| location["name"] == "Archive")
            .unwrap()["id"]
            .clone();
        Self {
            api,
            writer,
            project,
            archive,
            root,
        }
    }

    fn id(&self) -> &str {
        self.project["id"].as_str().unwrap()
    }

    pub(super) async fn move_to(
        &self,
        profile: Uuid,
        source: &Value,
        destination: &Value,
        status: u16,
    ) -> Value {
        let response = self
            .api
            .client
            .post(format!("{}/{}/move", self.api.endpoint, self.id()))
            .header("X-Prism3D-Profile", profile.to_string())
            .json(&json!({
                "source_id":source["location_id"],
                "location_revision":source["location_revision"],
                "location_id":destination,
            }))
            .send()
            .await
            .unwrap();
        response_json(response, status).await
    }

    async fn detail(&self, profile: Uuid) -> Value {
        response_json(
            self.api
                .get(&format!("/{}", self.id()), Some(profile))
                .await,
            200,
        )
        .await
    }

    async fn download(&self, project: &Value) -> Response {
        let id = project["id"].as_str().unwrap();
        let revision = project["revision_id"].as_str().unwrap();
        self.api
            .get(
                &format!("/{id}/revisions/{revision}/download"),
                Some(self.writer),
            )
            .await
    }

    pub(super) async fn save_step(
        &self,
        save_id: Uuid,
        parent: Option<&Value>,
        bytes: &'static [u8],
    ) -> Response {
        let mut form = Form::new()
            .text("save_id", save_id.to_string())
            .part("file", Part::bytes(bytes).file_name("mount.step"));
        if let Some(parent) = parent {
            form = form.text(
                "parent_revision_id",
                parent["revision_id"].as_str().unwrap().to_owned(),
            );
        }
        self.api
            .client
            .post(format!("{}/{}/files", self.api.endpoint, self.id()))
            .header("X-Prism3D-Profile", self.writer.to_string())
            .header("X-Prism3D-Upload", "1")
            .multipart(form)
            .send()
            .await
            .unwrap()
    }

    pub(super) async fn step_download(&self, saved: &Value) -> Response {
        let revision = saved["revision_id"].as_str().unwrap();
        self.api
            .get(
                &format!("/{}/revisions/{revision}/download", self.id()),
                Some(self.writer),
            )
            .await
    }

    // Model a subsequent save: no new import receipt, and potentially different parts.
    async fn retain(&self, bytes_from: &Value) -> Uuid {
        let revision = Uuid::new_v4();
        owner_sql!(self.api.pool(), sqlx::query(
            "insert into project_file_revisions
                (id, file_id, saved_by, origin, source_url, manifest, manifest_sha256, revision_number)
             select $1, original.file_id, original.saved_by, original.origin,
                    original.source_url, package.manifest, package.manifest_sha256, 2
             from project_file_revisions original, project_file_revisions package
             where original.id = $2 and package.id = $3",
        )
        .bind(revision)
        .bind(Uuid::parse_str(self.project["revision_id"].as_str().unwrap()).unwrap())
        .bind(Uuid::parse_str(bytes_from["revision_id"].as_str().unwrap()).unwrap()), execute)
        .unwrap();
        revision
    }
}

#[tokio::test]
async fn moving_a_project_keeps_the_models_and_exact_inputs_of_a_layout() {
    let storage = Rustfs::start().await;
    let case = LibraryMove::start(&storage, &storage.server.endpoint).await;
    let input = response_json(case.save_step(Uuid::new_v4(), None, b"geometry").await, 201).await;
    let revision = case.project["revision_id"].as_str().unwrap();
    let url = format!(
        "{}/{}/revisions/{revision}/inputs",
        case.api.endpoint,
        case.id()
    );
    let sources = json!({"revision_ids":[input["revision_id"]],"tool":"Plate editor","settings":"rotate 30°"});
    let response = case
        .api
        .client
        .put(url)
        .header("X-Prism3D-Profile", case.writer.to_string())
        .json(&sources)
        .send()
        .await
        .unwrap();
    assert_eq!(response_json(response, 200).await, sources);
    let path = format!("/{}/files", case.id());
    let history = || case.api.get(&path, Some(case.writer));
    let before = response_json(history().await, 200).await;
    assert_eq!(before["files"][0]["revisions"][0]["derivation"], sources);
    case.move_to(case.writer, &case.project, &case.archive, 200)
        .await;
    let after = response_json(history().await, 200).await;
    assert_eq!(after["files"], before["files"]);
    assert_eq!(after["models"], before["models"]);
    assert_ne!(after["generation"], before["generation"]);
    assert_eq!(
        case.step_download(&input).await.bytes().await.unwrap(),
        &b"geometry"[..]
    );
}

#[tokio::test]
async fn every_file_revision_moves_even_when_the_original_location_loses_the_bytes() {
    let storage = Rustfs::start().await;
    let case = LibraryMove::start(&storage, &storage.server.endpoint).await;
    let first = response_json(case.save_step(Uuid::new_v4(), None, b"one").await, 201).await;
    let receipt = Uuid::new_v4();
    let next = response_json(case.save_step(receipt, Some(&first), b"two").await, 201).await;
    let archived = case
        .move_to(case.writer, &case.project, &case.archive, 200)
        .await;
    assert_eq!(archived["file_count"], 2);
    remove_part(&storage, b"one").await;
    remove_part(&storage, b"two").await;
    assert_eq!(
        case.step_download(&first).await.bytes().await.unwrap(),
        &b"one"[..]
    );
    assert_eq!(
        case.step_download(&next).await.bytes().await.unwrap(),
        &b"two"[..]
    );
    assert_eq!(
        response_json(case.save_step(receipt, Some(&first), b"two").await, 200).await,
        next
    );
    case.move_to(case.writer, &archived, &case.project["location_id"], 200)
        .await;
    assert_eq!(
        case.step_download(&first).await.bytes().await.unwrap(),
        &b"one"[..]
    );
    assert_eq!(
        case.step_download(&next).await.bytes().await.unwrap(),
        &b"two"[..]
    );
    overwrite_blob(&storage, &blob_key(b"one"), ByteStream::from_static(b"bad")).await;
    response_json(case.step_download(&first).await, 503).await;
    let source = case.detail(case.writer).await;
    case.move_to(case.writer, &source, &case.archive, 503).await;
    assert_eq!(case.detail(case.writer).await, source);
}

#[tokio::test]
async fn a_move_during_a_save_rejects_the_old_binding_and_allows_a_retry() {
    let storage = Rustfs::start().await;
    let (relay, task, reading, resume) =
        settings::gated_rustfs_relay(storage.server.endpoint.clone(), reqwest::Method::GET).await;
    let case = LibraryMove::start(&storage, &relay).await;
    let first = response_json(case.save_step(Uuid::new_v4(), None, b"one").await, 201).await;
    let save_id = Uuid::new_v4();
    // Reusing the same bytes forces a verification GET before publication.
    let save = || case.save_step(save_id, Some(&first), b"one");
    let (stale, ()) = tokio::join!(save(), async {
        tokio::time::timeout(Duration::from_secs(10), reading.notified())
            .await
            .unwrap();
        case.move_to(case.writer, &case.project, &case.archive, 200)
            .await;
        resume.notify_one();
    });
    response_json(stale, 409).await;
    let saved = response_json(save().await, 201).await;
    assert_eq!(response_json(save().await, 200).await, saved);
    remove_part(&storage, b"one").await;
    assert_eq!(
        case.step_download(&saved).await.bytes().await.unwrap(),
        &b"one"[..]
    );
    task.abort();
}

#[tokio::test]
async fn saving_a_file_while_a_move_reads_the_source_prevents_the_switch() {
    let storage = Rustfs::start().await;
    let (relay, task, reading, resume) =
        settings::gated_rustfs_relay(storage.server.endpoint.clone(), reqwest::Method::GET).await;
    let case = LibraryMove::start(&storage, &relay).await;
    let (_, first) = tokio::join!(
        case.move_to(case.writer, &case.project, &case.archive, 409),
        async {
            tokio::time::timeout(Duration::from_secs(10), reading.notified())
                .await
                .unwrap();
            let saved = case.save_step(Uuid::new_v4(), None, b"new file").await;
            resume.notify_one();
            response_json(saved, 201).await
        }
    );
    assert_eq!(
        case.detail(case.writer).await["location_id"],
        case.project["location_id"]
    );
    assert_eq!(
        case.step_download(&first).await.bytes().await.unwrap(),
        &b"new file"[..]
    );
    task.abort();
}

#[tokio::test]
async fn only_writers_can_move_from_the_confirmed_source_or_replay_a_move() {
    let storage = Rustfs::start().await;
    let case = LibraryMove::start(&storage, &storage.server.endpoint).await;
    let source = &case.project;
    let reader = Uuid::new_v4();
    owner_sql!(
        case.api.pool(),
        sqlx::query(
            "insert into project_members (project_id, profile_id, access) values ($1,$2,'read')",
        )
        .bind(Uuid::parse_str(case.id()).unwrap())
        .bind(reader),
        execute
    )
    .unwrap();
    assert_eq!(case.detail(reader).await["can_move"], false);
    for profile in [reader, Uuid::new_v4()] {
        case.move_to(profile, source, &case.archive, 404).await;
    }
    let mut stale = source.clone();
    stale["location_id"] = json!(Uuid::new_v4());
    case.move_to(case.writer, &stale, &case.archive, 409).await;
    assert_eq!(case.detail(case.writer).await, case.project);

    let mut expected = case.project.clone();
    expected["location_id"] = case.archive.clone();
    expected["location_name"] = json!("Archive");
    assert_eq!(expected["can_move"], true);
    let moved = case.move_to(case.writer, source, &case.archive, 200).await;
    assert_new_binding(expected, &moved);
    assert_eq!(
        case.move_to(case.writer, source, &case.archive, 200).await,
        moved
    );
    case.move_to(reader, source, &case.archive, 404).await;
    assert_eq!(case.detail(reader).await["location_id"], case.archive);
    originals::assert_bytes(&case.api, reader, &moved, &fixture()).await;
    assert_roundtrip(case.download(&case.project).await).await;
}

#[tokio::test]
async fn moves_verify_originals_at_both_locations_and_can_restore_a_missing_copy() {
    let storage = Rustfs::start().await;
    let case = LibraryMove::start(&storage, &storage.server.endpoint).await;
    let source = &case.project;
    let key = blob_key(&fixture());
    let damage = || overwrite_blob(&storage, &key, ByteStream::from_static(b"broken"));
    damage().await;
    case.move_to(case.writer, source, &case.archive, 503).await;
    assert_eq!(case.detail(case.writer).await, *source);
    remove_part(&storage, &fixture()).await;
    let repair = form(Uuid::new_v4(), "Repair", SOURCE, fixture());
    response_json(case.api.import(case.writer, repair).await, 201).await;
    let archived = case.move_to(case.writer, source, &case.archive, 200).await;
    damage().await;
    case.move_to(case.writer, &archived, &source["location_id"], 503)
        .await;
    assert_eq!(case.detail(case.writer).await, archived);
    originals::assert_bytes(&case.api, case.writer, &archived, &fixture()).await;
    remove_part(&storage, &fixture()).await;
    let restored = case
        .move_to(case.writer, &archived, &source["location_id"], 200)
        .await;
    originals::assert_bytes(&case.api, case.writer, &restored, &fixture()).await;
}

fn assert_new_binding(mut expected: Value, moved: &Value) {
    let revision = &moved["location_revision"];
    assert!(Uuid::parse_str(revision.as_str().unwrap()).is_ok());
    assert_ne!(*revision, expected["location_revision"]);
    expected["location_revision"] = revision.clone();
    assert_eq!(*moved, expected);
}

#[tokio::test]
async fn moving_away_and_back_invalidates_both_in_flight_and_replayed_moves() {
    let storage = Rustfs::start().await;
    let (relay, task, reading, resume) =
        settings::gated_rustfs_relay(storage.server.endpoint.clone(), reqwest::Method::GET).await;
    let case = LibraryMove::start(&storage, &relay).await;
    let source = &case.project;
    let stale = || case.move_to(case.writer, source, &case.archive, 409);
    let (_, restored) = tokio::join!(stale(), async {
        tokio::time::timeout(Duration::from_secs(10), reading.notified())
            .await
            .unwrap();
        let moved = case.move_to(case.writer, source, &case.archive, 200).await;
        let restored = case
            .move_to(case.writer, &moved, &source["location_id"], 200)
            .await;
        assert_ne!(restored["location_revision"], moved["location_revision"]);
        assert_new_binding(source.clone(), &restored);
        resume.notify_one();
        restored
    });
    // The stale replay must fail before reading storage, not merely when
    // switching after a successful copy.
    corrupt_model(&storage).await;
    stale().await;
    assert_eq!(case.detail(case.writer).await, restored);
    task.abort();
}

async fn remove_part(storage: &Rustfs, bytes: &[u8]) {
    storage
        .s3
        .delete_object()
        .bucket(&storage.bucket)
        .key(blob_key(bytes))
        .send()
        .await
        .unwrap();
}

#[tokio::test]
async fn a_new_revision_during_copy_blocks_the_switch_and_retry_moves_all_history() {
    let storage = Rustfs::start().await;
    // The second import reads back shared parts. Only the move reads the
    // original archive of the first project, so gate that exact object.
    let original = blob_key(&fixture());
    let (relay, task, reading, resume) =
        settings::gated_relay(storage.server.endpoint.clone(), move |request| {
            request.method() == reqwest::Method::GET && request.uri().path().ends_with(&original)
        })
        .await;
    let case = LibraryMove::start(&storage, &relay).await;
    let source = &case.project;
    let mut zip = ZipWriter::new_append(Cursor::new(fixture())).unwrap();
    zip.start_file("Metadata/extra.config", SimpleFileOptions::default())
        .unwrap();
    zip.write_all(b"extra settings").unwrap();
    let upload = form(
        Uuid::new_v4(),
        "Other",
        SOURCE,
        zip.finish().unwrap().into_inner(),
    );
    let other = response_json(case.api.import(case.writer, upload).await, 201).await;
    let (_, revision) = tokio::join!(
        case.move_to(case.writer, source, &case.archive, 409),
        async {
            tokio::time::timeout(Duration::from_secs(10), reading.notified())
                .await
                .unwrap();
            let revision = case.retain(&other).await;
            resume.notify_one();
            revision
        },
    );
    assert_eq!(case.detail(case.writer).await, case.project);
    assert_roundtrip(case.download(&case.project).await).await;

    let moved = case.move_to(case.writer, source, &case.archive, 200).await;
    assert_eq!(
        case.download(&other).await.status(),
        200,
        "shared parts at source"
    );
    // Remove the only RustFS copy. A round trip must restore even the part
    // used only by the retained revision, not the Library's import receipt.
    remove_part(&storage, b"extra settings").await;
    assert_eq!(case.download(&other).await.status(), 503);
    let restored = case
        .move_to(case.writer, &moved, &source["location_id"], 200)
        .await;
    assert_new_binding(source.clone(), &restored);
    assert_eq!(case.download(&other).await.status(), 200);
    assert_roundtrip(case.download(&case.project).await).await;
    let ids: Vec<Uuid> = owner_sql!(
        case.api.pool(),
        sqlx::query_scalar(
            "select id from project_file_revisions where file_id =
         (select file_id from project_file_revisions where id = $1)",
        )
        .bind(Uuid::parse_str(case.project["revision_id"].as_str().unwrap()).unwrap()),
        fetch_all
    )
    .unwrap();
    assert_eq!(ids.len(), 2);
    assert!(ids.contains(&revision));
    task.abort();
}

pub(super) async fn corrupt_model(storage: &Rustfs) {
    // Same expanded size and valid gzip, but not the bytes named by the key.
    let mut gzip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    gzip.write_all(b"<wrong/>").unwrap();
    overwrite_blob(
        storage,
        &blob_key(b"<model/>"),
        ByteStream::from(gzip.finish().unwrap()),
    )
    .await;
}

#[tokio::test]
async fn a_bad_source_part_does_not_poison_the_immutable_destination_on_retry() {
    let storage = Rustfs::start().await;
    let case = LibraryMove::start(&storage, &storage.server.endpoint).await;
    let source = &case.project;
    corrupt_model(&storage).await;
    case.move_to(case.writer, source, &case.archive, 503).await;
    assert_eq!(case.detail(case.writer).await, case.project);

    // Repair only the source by reimporting a known-good copy of the part.
    remove_part(&storage, b"<model/>").await;
    let repair = form(Uuid::new_v4(), "Known good", SOURCE, fixture());
    response_json(case.api.import(case.writer, repair).await, 201).await;
    case.move_to(case.writer, source, &case.archive, 200).await;
    assert_roundtrip(case.download(&case.project).await).await;
}

#[tokio::test]
async fn a_corrupt_existing_destination_part_cannot_replace_a_working_source() {
    let storage = Rustfs::start().await;
    let case = LibraryMove::start(&storage, &storage.server.endpoint).await;
    let source = &case.project["location_id"];
    let archived = case
        .move_to(case.writer, &case.project, &case.archive, 200)
        .await;
    corrupt_model(&storage).await;
    case.move_to(case.writer, &archived, source, 503).await;
    assert_eq!(case.detail(case.writer).await, archived);
    assert_roundtrip(case.download(&case.project).await).await;
    remove_part(&storage, b"<model/>").await;
    let restored = case.move_to(case.writer, &archived, source, 200).await;
    assert_new_binding(case.project.clone(), &restored);
    assert_roundtrip(case.download(&case.project).await).await;
}

#[tokio::test]
async fn a_retained_revision_with_a_bad_manifest_digest_prevents_a_move() {
    let storage = Rustfs::start().await;
    let case = LibraryMove::start(&storage, &storage.server.endpoint).await;
    let revision = case.retain(&case.project).await;
    owner_sql!(
        case.api.pool(),
        sqlx::query("update project_file_revisions set manifest_sha256 = $1 where id = $2")
            .bind(&[0u8; 32][..])
            .bind(revision),
        execute
    )
    .unwrap();
    case.move_to(case.writer, &case.project, &case.archive, 503)
        .await;
    assert_eq!(case.detail(case.writer).await, case.project);
    assert_roundtrip(case.download(&case.project).await).await;
}

#[tokio::test]
async fn losing_write_access_during_copy_prevents_the_switch() {
    let storage = Rustfs::start().await;
    let (relay, task, reading, resume) =
        settings::gated_rustfs_relay(storage.server.endpoint.clone(), reqwest::Method::GET).await;
    let case = LibraryMove::start(&storage, &relay).await;
    let source = &case.project;
    tokio::join!(
        case.move_to(case.writer, source, &case.archive, 404),
        async {
            tokio::time::timeout(Duration::from_secs(10), reading.notified())
                .await
                .unwrap();
            owner_sql!(
                case.api.pool(),
                sqlx::query("update project_members set access = 'read' where profile_id = $1")
                    .bind(case.writer),
                execute
            )
            .unwrap();
            resume.notify_one();
        }
    );
    let project = case.detail(case.writer).await;
    assert_eq!(project["can_move"], false);
    assert_eq!(project["location_id"], source["location_id"]);
    assert_roundtrip(case.download(&project).await).await;
    task.abort();
}
