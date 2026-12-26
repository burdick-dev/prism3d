//! Exercise the owner port on the selected engine. The journal records here
//! stand for Storage receipts; acquiring and checking pins is a separate port.

use prism3d_contracts::snapshots_v1::{
    ExternalRequirement, History, Module, OwnerAction, OwnerCapture, SnapshotError, SnapshotKey,
};
use prism3d_contracts::storage::objects_v1::{Content, ObjectRef};
use prism3d_snapshots::Config;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::Pool;
use crate::test_database::{database, sql};
use crate::three_mf::Manifest;

const LINEAGE: Uuid = Uuid::from_u128(1);
const LIBRARY: Uuid = Uuid::from_u128(2);
const ARCHIVE: Uuid = Uuid::from_u128(3);
const PROJECT: Uuid = Uuid::from_u128(4);
const FILE: Uuid = Uuid::from_u128(5);
const REVISION: Uuid = Uuid::from_u128(6);

async fn capture(
    pool: &Pool,
    lineage: Option<Uuid>,
    requirements: Vec<ExternalRequirement>,
) -> Result<OwnerCapture, SnapshotError> {
    let directory = tempfile::tempdir().unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        tokio::fs::set_permissions(directory.path(), std::fs::Permissions::from_mode(0o700))
            .await
            .unwrap();
    }
    let config = Config {
        namespace: Uuid::from_u128(100).into(),
        directory: directory.path().canonicalize().unwrap(),
        requirements,
    };
    let participant = pool.snapshot(config, lineage);
    let key = SnapshotKey {
        history: History {
            installation: Uuid::from_u128(101).into(),
            timeline: Uuid::from_u128(102).into(),
        },
        id: Uuid::new_v4().into(),
    };
    let grant = participant.grant(key, OwnerAction::Capture);
    participant.port.capture(&grant, key).await
}

async fn bind(pool: &Pool) {
    sql!(
        pool,
        query,
        "insert into project_managed_storage(lineage, contract_version) values ($1, 1)",
        [LINEAGE],
        execute
    )
    .unwrap();
    sql!(
        pool,
        query,
        "insert into project_storage_locations(id, name, kind)
         values ($1, 'Library', 'managed'), ($2, 'Archive', 'managed')",
        [LIBRARY, ARCHIVE],
        execute
    )
    .unwrap();
}

fn object(id: u128, bytes: &[u8]) -> ObjectRef {
    ObjectRef {
        object: Uuid::from_u128(id).into(),
        content: Content {
            bytes: u64::try_from(bytes.len()).unwrap(),
            sha256: Sha256::digest(bytes).into(),
        },
    }
}

async fn publish(pool: &Pool, location: Uuid, reference: ObjectRef) {
    sql!(
        pool,
        query,
        "insert into project_managed_objects(location_id, digest, size, object_id)
         values ($1, $2, $3, $4)",
        [
            location,
            reference.content.sha256.to_vec(),
            i64::try_from(reference.content.bytes).unwrap(),
            Uuid::from(reference.object),
        ],
        execute
    )
    .unwrap();
}

fn original(content: Content) -> Value {
    json!({"file_name":"plate.gcode", "size":content.bytes, "sha256":hex::encode(content.sha256)})
}

async fn artifact(pool: &Pool, location: Option<Uuid>, reference: ObjectRef) {
    sql!(
        pool,
        query,
        "insert into project_artifacts(profile_id, upload_id, location_id, kind, original, plates)
         values ($1, $2, $3, 'gcode', $4, '[{\"number\":1}]')",
        [
            Uuid::new_v4(),
            Uuid::new_v4(),
            location,
            original(reference.content)
        ],
        execute
    )
    .unwrap();
}

async fn package(pool: &Pool, archive: Content, part: Content) {
    package_at_source(pool, (PROJECT, FILE, REVISION), archive, part).await;
}

async fn package_at_source(
    pool: &Pool,
    (project, file, revision): (Uuid, Uuid, Uuid),
    archive: Content,
    part: Content,
) {
    sql!(
        pool,
        query,
        "insert into projects(id, title, location_id) values ($1, 'Clip', $2)",
        [project, LIBRARY],
        execute
    )
    .unwrap();
    sql!(
        pool,
        query,
        "insert into project_files(id, project_id, kind, file_name)
         values ($1, $2, 'print', 'clip.3mf')",
        [file, project],
        execute
    )
    .unwrap();
    let digest = hex::encode(part.sha256);
    let manifest: Manifest = serde_json::from_value(json!({"parts":[
        {"path":"3D/clip.model", "digest":digest, "size":part.bytes},
        {"path":"3D/copy.model", "digest":digest, "size":part.bytes}
    ]}))
    .unwrap();
    let checksum = Sha256::digest(serde_json::to_vec(&manifest).unwrap()).to_vec();
    let mut upload = original(archive);
    upload["file_name"] = json!("clip.3mf");
    sql!(
        pool,
        query,
        "insert into project_file_revisions
         (id, file_id, saved_by, origin, original, manifest, manifest_sha256)
         values ($1, $2, $3, 'own_design', $4, $5, $6)",
        [
            revision,
            file,
            Uuid::new_v4(),
            upload,
            sqlx::types::Json(&manifest),
            checksum
        ],
        execute
    )
    .unwrap();
}

async fn hold(pool: &Pool, project: Uuid, inputs: &[ObjectRef]) {
    let operation = Uuid::new_v4();
    sql!(
        pool,
        query,
        "insert into project_tier_moves
         (project_id, operation_id, profile_id, policy_id, policy_revision, source_id,
          location_revision, fingerprint, eligible_since, destination_id)
         select id, $1, $2, $3, $4, location_id, location_revision, $5, created_at, $6
         from projects where id = $7",
        [
            operation,
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
            vec![1_u8; 32],
            ARCHIVE,
            project,
        ],
        execute
    )
    .unwrap();
    for input in inputs {
        sql!(
            pool,
            query,
            "insert into project_tier_inputs(operation_id, digest) values ($1, $2)",
            [operation, input.content.sha256.to_vec()],
            execute
        )
        .unwrap();
    }
}

async fn partial_copy(pool: &Pool) -> [ObjectRef; 3] {
    bind(pool).await;
    let archive = object(10, b"archive");
    let part = object(11, b"part");
    let copy = object(12, b"part");
    package(pool, archive.content, part.content).await;
    publish(pool, LIBRARY, archive).await;
    publish(pool, LIBRARY, part).await;
    hold(pool, PROJECT, &[archive, part]).await;
    publish(pool, ARCHIVE, copy).await;
    [archive, part, copy]
}

async fn captured_objects(pool: &Pool) -> Vec<ObjectRef> {
    let mut report = capture(pool, Some(LINEAGE), vec![]).await.unwrap();
    report.objects.sort_by_key(|item| Uuid::from(item.object));
    report.objects
}

#[tokio::test]
async fn pending_tiers_select_only_published_destination_copies_until_withdrawal() {
    let db = database().await;
    let pool = &db.pool;
    let [archive, part, copy] = partial_copy(pool).await;
    publish(pool, ARCHIVE, object(13, b"unrelated")).await;
    let other = Uuid::new_v4();
    sql!(
        pool,
        query,
        "insert into project_storage_locations(id, name, kind) values ($1, 'Other', 'managed')",
        [other],
        execute
    )
    .unwrap();
    publish(pool, other, object(14, b"archive")).await;
    assert_eq!(captured_objects(pool).await, [archive, part, copy]);

    // The second move shares the same publication. The archive itself still
    // has only an intent, with no Storage object to pin.
    let second = Uuid::new_v4();
    let ids = (second, Uuid::new_v4(), Uuid::new_v4());
    package_at_source(pool, ids, archive.content, part.content).await;
    hold(pool, second, &[archive, part]).await;
    sql!(
        pool,
        query,
        "insert into project_managed_objects(location_id, digest, size) values ($1, $2, 7)",
        [ARCHIVE, archive.content.sha256.to_vec()],
        execute
    )
    .unwrap();
    assert_eq!(captured_objects(pool).await, [archive, part, copy]);

    sql!(pool, query, "delete from project_tier_moves", [], execute).unwrap();
    assert_eq!(captured_objects(pool).await, [archive, part]);
}

#[tokio::test]
async fn tier_copies_must_agree_with_committed_bytes_and_a_pending_move() {
    let db = database().await;
    let pool = &db.pool;
    let [archive, part, copy] = partial_copy(pool).await;
    let mut wrong = object(13, b"archive");
    wrong.content.bytes += 1;
    publish(pool, ARCHIVE, wrong).await;
    let refused = Err(SnapshotError::Unverified);
    assert_eq!(capture(pool, Some(LINEAGE), vec![]).await, refused);
    sql!(
        pool,
        query,
        "delete from project_managed_objects where object_id = $1",
        [Uuid::from(wrong.object)],
        execute
    )
    .unwrap();
    artifact(pool, Some(ARCHIVE), copy).await;
    assert_eq!(captured_objects(pool).await, [archive, part, copy]);

    // Finishing a switch must have removed all of its input holds.
    sql!(
        pool,
        query,
        "update project_tier_moves set switched = true",
        [],
        execute
    )
    .unwrap();
    assert_eq!(capture(pool, Some(LINEAGE), vec![]).await, refused);
}

#[tokio::test]
async fn committed_versions_are_selected_once_per_location() {
    let db = database().await;
    let pool = &db.pool;
    bind(pool).await;
    let archive = object(10, b"original ZIP");
    let part = object(11, b"shared bytes");
    let private = object(12, b"private upload");
    let other = object(13, b"shared bytes");
    let removed = object(14, b"removed upload");
    package(pool, archive.content, part.content).await;
    artifact(pool, Some(LIBRARY), part).await;
    artifact(pool, Some(LIBRARY), private).await;
    artifact(pool, Some(ARCHIVE), other).await;
    artifact(pool, None, removed).await;
    for item in [archive, part, private, removed, object(15, b"orphan")] {
        publish(pool, LIBRARY, item).await;
    }
    publish(pool, ARCHIVE, other).await;
    sql!(
        pool,
        query,
        "insert into project_managed_objects(location_id, digest, size) values ($1, $2, 1)",
        [LIBRARY, vec![22_u8; 32]],
        execute
    )
    .unwrap();
    sql!(
        pool,
        query,
        "insert into project_managed_releases(object_id, digest, size) values ($1, $2, 1)",
        [Uuid::from_u128(23), vec![23_u8; 32]],
        execute
    )
    .unwrap();

    let mut report = capture(pool, Some(LINEAGE), vec![]).await.unwrap();
    assert_eq!(report.image.owner.module, Module::Projects);
    assert_eq!(
        Uuid::from(report.image.owner.namespace),
        Uuid::from_u128(0x76cab827_5675_4551_9617_dc1239e0dd6f)
    );
    report.objects.sort_by_key(|item| Uuid::from(item.object));
    assert_eq!(report.objects, [archive, part, private, other]);
}

#[tokio::test]
async fn private_uploads_beyond_the_first_manifest_page_are_still_required() {
    let db = database().await;
    let pool = &db.pool;
    bind(pool).await;
    let mut expected = Vec::new();
    for n in 1_u8..=40 {
        let upload = object(u128::from(n), &[n]);
        artifact(pool, Some(LIBRARY), upload).await;
        publish(pool, LIBRARY, upload).await;
        expected.push(upload);
    }
    let mut report = capture(pool, Some(LINEAGE), vec![]).await.unwrap();
    report.objects.sort_by_key(|item| Uuid::from(item.object));
    assert_eq!(report.objects, expected);
}

#[tokio::test]
async fn an_intent_wrong_size_or_foreign_copy_cannot_replace_a_missing_link() {
    let db = database().await;
    let pool = &db.pool;
    bind(pool).await;
    let upload = object(20, b"G1 X1 E2");
    artifact(pool, Some(LIBRARY), upload).await;
    publish(pool, ARCHIVE, object(21, b"G1 X1 E2")).await;
    let refused = Err(SnapshotError::Unverified);
    assert_eq!(capture(pool, Some(LINEAGE), vec![]).await, refused);
    sql!(
        pool,
        query,
        "insert into project_managed_objects(location_id, digest, size) values ($1, $2, 8)",
        [LIBRARY, upload.content.sha256.to_vec()],
        execute
    )
    .unwrap();
    assert_eq!(capture(pool, Some(LINEAGE), vec![]).await, refused);
    sql!(
        pool,
        query,
        "update project_managed_objects set object_id = $1, size = 7 where location_id = $2",
        [Uuid::from(upload.object), LIBRARY],
        execute
    )
    .unwrap();
    assert_eq!(capture(pool, Some(LINEAGE), vec![]).await, refused);
    sql!(
        pool,
        query,
        "update project_managed_objects set size = 8 where location_id = $1",
        [LIBRARY],
        execute
    )
    .unwrap();
    assert_eq!(
        capture(pool, Some(LINEAGE), vec![]).await.unwrap().objects,
        [upload]
    );
}

#[tokio::test]
async fn a_package_requires_every_part_and_an_intact_manifest() {
    let db = database().await;
    let pool = &db.pool;
    bind(pool).await;
    let archive = object(10, b"archive");
    let part = object(11, b"part");
    package(pool, archive.content, part.content).await;
    publish(pool, LIBRARY, archive).await;
    assert_eq!(
        capture(pool, Some(LINEAGE), vec![]).await,
        Err(SnapshotError::Unverified)
    );
    publish(pool, LIBRARY, part).await;
    sql!(
        pool,
        query,
        "update project_file_revisions set manifest_sha256 = $1",
        [vec![0_u8; 32]],
        execute
    )
    .unwrap();
    assert_eq!(
        capture(pool, Some(LINEAGE), vec![]).await,
        Err(SnapshotError::Unverified)
    );
}

#[tokio::test]
async fn even_an_empty_binding_requires_the_verified_storage_lineage() {
    let db = database().await;
    let pool = &db.pool;
    bind(pool).await;
    for lineage in [None, Some(Uuid::from_u128(44))] {
        assert_eq!(
            capture(pool, lineage, vec![]).await,
            Err(SnapshotError::Diverged)
        );
    }
    assert_eq!(
        capture(pool, Some(LINEAGE), vec![]).await.unwrap().objects,
        []
    );
}

#[tokio::test]
async fn external_identity_cannot_disguise_a_lost_managed_binding() {
    let db = database().await;
    let pool = &db.pool;
    bind(pool).await;
    artifact(pool, Some(LIBRARY), object(10, b"private")).await;
    sql!(
        pool,
        query,
        "delete from project_managed_storage",
        [],
        execute
    )
    .unwrap();
    let data = ExternalRequirement::Data(Uuid::from_u128(82).into());
    assert_eq!(
        capture(pool, None, vec![data]).await,
        Err(SnapshotError::Unverified)
    );
}

#[tokio::test]
async fn legacy_bytes_need_a_data_identity_not_just_a_key() {
    let db = database().await;
    let pool = &db.pool;
    sql!(
        pool,
        query,
        "insert into project_storage_locations(id, name, kind)
         values ($1, 'Library', 'deployment')",
        [LIBRARY],
        execute
    )
    .unwrap();
    let upload = object(10, b"legacy");
    artifact(pool, Some(LIBRARY), upload).await;
    let key = ExternalRequirement::Key(Uuid::from_u128(81).into());
    assert_eq!(
        capture(pool, None, vec![key]).await,
        Err(SnapshotError::ExportFailed)
    );
    let data = ExternalRequirement::Data(Uuid::from_u128(82).into());
    let report = capture(pool, None, vec![data]).await.unwrap();
    assert_eq!(report.objects, []);
    assert_eq!(report.requirements, [data]);
}

#[tokio::test]
async fn editable_copies_need_external_data_even_in_a_managed_library() {
    let db = database().await;
    let pool = &db.pool;
    bind(pool).await;
    let archive = object(10, b"archive");
    let part = object(11, b"part");
    package(pool, archive.content, part.content).await;
    publish(pool, LIBRARY, archive).await;
    publish(pool, LIBRARY, part).await;
    sql!(
        pool,
        query,
        "insert into project_working_paths(project_id, path, revision_id, location_id)
         values ($1, 'clip.3mf', $2, $3)",
        [PROJECT, REVISION, LIBRARY],
        execute
    )
    .unwrap();
    assert_eq!(
        capture(pool, Some(LINEAGE), vec![]).await,
        Err(SnapshotError::ExportFailed)
    );
    sql!(
        pool,
        query,
        "delete from project_working_paths",
        [],
        execute
    )
    .unwrap();
    sql!(
        pool,
        query,
        "insert into project_working_directories
         (project_id, location_revision, generation, manifest)
         select id, location_revision, 1, $1 from projects",
        [b"{}".to_vec()],
        execute
    )
    .unwrap();
    assert_eq!(
        capture(pool, Some(LINEAGE), vec![]).await,
        Err(SnapshotError::ExportFailed)
    );
    let data = ExternalRequirement::Data(Uuid::from_u128(82).into());
    let mut report = capture(pool, Some(LINEAGE), vec![data]).await.unwrap();
    assert_eq!(report.requirements, [data]);
    report.objects.sort_by_key(|item| Uuid::from(item.object));
    assert_eq!(report.objects, [archive, part]);
}
