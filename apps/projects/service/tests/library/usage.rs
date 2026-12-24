use super::revisions::{Library, upload, uuid};
use super::*;
use project_service::accounting;

const CONFIG: &[u8] = b"<config/>";

fn totals(blobs: usize, bytes: usize, shared: usize) -> Value {
    json!({"blob_count":blobs, "payload_bytes":bytes, "shared_bytes":shared})
}

async fn usage(api: &Api, project: Uuid, profile: Uuid) -> Value {
    response_json(
        api.get(&format!("/{project}/usage"), Some(profile)).await,
        200,
    )
    .await
}

async fn selected(case: &Library, revision: Uuid) -> Value {
    let path = format!("/{}/revisions/{revision}/usage", case.id);
    response_json(case.api.get(&path, Some(case.writer)).await, 200).await
}

// The two config paths in the fixture deliberately store the same bytes.
fn parts() -> usize {
    PARTS
        .iter()
        .map(|(_, text)| *text)
        .collect::<std::collections::BTreeSet<_>>()
        .iter()
        .map(|text| text.len())
        .sum()
}

#[tokio::test]
async fn count_originals_and_parts_once_even_when_a_part_is_also_a_loose_file() {
    let storage = Rustfs::start().await;
    let case = Library::start(&storage).await;
    let archive = fixture().len();
    let size = archive + parts();
    let first = usage(&case.api, case.id, case.writer).await;
    assert_eq!(
        first,
        json!({
            "location_id":case.imported["location_id"],"generation":1,
            "project":totals(5, size, 0)
        })
    );
    let root = uuid(&case.imported["revision_id"]);
    let mut zip = ZipWriter::new_append(Cursor::new(fixture())).unwrap();
    zip.set_comment("new metadata").unwrap();
    let updated = zip.finish().unwrap().into_inner();
    let edit = upload(Uuid::new_v4(), FILE_NAME, &updated, Some(root));
    let saved = case.save(edit, 201).await;
    let loose = case
        .save(upload(Uuid::new_v4(), "config.txt", CONFIG, None), 201)
        .await;
    let report = selected(&case, uuid(&saved["revision_id"])).await;
    assert_eq!(report["project"], totals(6, size + updated.len(), parts()));
    assert_eq!(report["branch"], totals(6, size + updated.len(), parts()));
    assert_eq!(
        report["revision"],
        totals(5, updated.len() + parts(), parts())
    );
    let file = selected(&case, uuid(&loose["revision_id"])).await;
    assert_eq!(file["revision"], totals(1, CONFIG.len(), CONFIG.len()));
    assert_eq!(file["branch"], file["revision"]);
    assert_eq!(file["generation"], 3);
}

#[tokio::test]
async fn branch_follows_edit_parents_not_save_order_input_links_or_equal_bytes() {
    let storage = Rustfs::start().await;
    let case = Library::start(&storage).await;
    let save = |data: &'static [u8], parent| upload(Uuid::new_v4(), "part.step", data, parent);
    let first = case.save(save(b"one", None), 201).await;
    let root = uuid(&first["revision_id"]);
    let a = case.save(save(b"left", Some(root)), 201).await;
    let b = case.save(save(b"right", Some(root)), 201).await;
    let child = case
        .save(save(b"one", Some(uuid(&a["revision_id"]))), 201)
        .await;
    let report = selected(&case, uuid(&child["revision_id"])).await;
    assert_eq!(report["revision"], totals(1, 3, 3));
    assert_eq!(report["branch"], totals(2, 7, 3));
    assert_eq!(
        report["project"],
        totals(8, fixture().len() + parts() + 12, 3)
    );
    let right = selected(&case, uuid(&b["revision_id"])).await;
    assert_eq!(right["branch"], totals(2, 8, 3));
    let path = format!("revisions/{root}/inputs");
    case.put(
        &path,
        json!({"revision_ids":[case.imported["revision_id"]]}),
        200,
    )
    .await;
    snapshot_export::snapshot(&case.api, case.id, case.writer).await;
    let after = selected(&case, uuid(&b["revision_id"])).await;
    assert_eq!(after["branch"], right["branch"]);
    assert_eq!(after["project"], report["project"]);
}

#[tokio::test]
async fn member_reports_do_not_disclose_other_projects_and_follow_membership() {
    let storage = Rustfs::start().await;
    let case = Library::start(&storage).await;
    let reader = lineage::add_reader(&case).await;
    let before = usage(&case.api, case.id, reader).await;
    let other = Uuid::new_v4();
    let import = form(Uuid::new_v4(), "Private", SOURCE, fixture());
    let hidden = response_json(case.api.import(other, import).await, 201).await;
    assert_eq!(usage(&case.api, case.id, reader).await, before);
    let path = format!("/{}/usage", case.id);
    response_json(case.api.get(&path, None).await, 401).await;
    response_json(case.api.get(&path, Some(other)).await, 404).await;
    let foreign = uuid(&hidden["revision_id"]);
    for id in [foreign.to_string(), "invalid".to_owned()] {
        let path = format!("/{}/revisions/{id}/usage", case.id);
        response_json(case.api.get(&path, Some(reader)).await, 404).await;
    }
    owner_sql!(
        case.api.pool(),
        sqlx::query("delete from project_members where project_id=$1 and profile_id=$2")
            .bind(case.id)
            .bind(reader),
        execute
    )
    .unwrap();
    response_json(case.api.get(&path, Some(reader)).await, 404).await;
}

#[tokio::test]
async fn location_accounting_counts_copies_separately_only_after_they_move() {
    let storage = Rustfs::start().await;
    let case = moves::LibraryMove::start(&storage, &storage.server.endpoint).await;
    let id = project_id(&case.project);
    let first = uuid(&case.project["location_id"]);
    let second = uuid(&case.archive);
    let pool = case.api.pool();
    let import = form(Uuid::new_v4(), "Private", SOURCE, fixture());
    response_json(case.api.import(Uuid::new_v4(), import).await, 201).await;
    let all = (fixture().len() + parts()) as u64;
    let shared = accounting::location(pool, first).await.unwrap();
    assert_eq!(
        (shared.blob_count, shared.payload_bytes, shared.shared_bytes),
        (5, all, all)
    );
    assert_eq!(
        accounting::location(pool, second)
            .await
            .unwrap()
            .payload_bytes,
        0
    );
    case.move_to(case.writer, &case.project, &case.archive, 200)
        .await;
    let moved = usage(&case.api, id, case.writer).await;
    assert_eq!(moved["location_id"], case.archive);
    // The restarted service has no filesystem root for the archive.
    let offline = Api::start_on(case.api.database.clone(), storage.config()).await;
    assert_eq!(usage(&offline, id, case.writer).await, moved);
    for location in [first, second] {
        let report = accounting::location(offline.pool(), location)
            .await
            .unwrap();
        assert_eq!((report.payload_bytes, report.shared_bytes), (all, 0));
    }
    assert!(accounting::location(pool, Uuid::new_v4()).await.is_err());
}

#[tokio::test]
async fn conflicting_sizes_for_the_same_payload_do_not_produce_a_partial_total() {
    let storage = Rustfs::start().await;
    let case = Library::start(&storage).await;
    let loose = upload(Uuid::new_v4(), "config.txt", CONFIG, None);
    let receipt = case.save(loose, 201).await;
    let pool = case.api.pool();
    let corrupt = if pool.postgres().is_some() {
        "update project_file_revisions set original=jsonb_set(original,'{size}','1') where id=$1"
    } else {
        "update project_file_revisions set original=json_set(original,'$.size',1) where id=$1"
    };
    owner_sql!(
        pool,
        sqlx::query(corrupt).bind(uuid(&receipt["revision_id"])),
        execute
    )
    .unwrap();
    let path = format!("/{}/usage", case.id);
    response_json(case.api.get(&path, Some(case.writer)).await, 503).await;
    assert!(matches!(
        accounting::location(pool, uuid(&case.imported["location_id"])).await,
        Err(accounting::Error::Invalid)
    ));
}

#[tokio::test]
async fn legacy_rebuilds_have_no_zip_charge_and_bad_manifests_fail_closed() {
    let storage = Rustfs::start().await;
    let case = Library::start(&storage).await;
    let pool = case.api.pool();
    owner_sql!(
        pool,
        sqlx::query("update project_file_revisions set original=null"),
        execute
    )
    .unwrap();
    let report = usage(&case.api, case.id, case.writer).await;
    assert_eq!(report["project"], totals(4, parts(), 0));
    owner_sql!(
        pool,
        sqlx::query("update project_file_revisions set manifest_sha256=$1").bind(&[0u8; 32][..]),
        execute
    )
    .unwrap();
    let path = format!("/{}/usage", case.id);
    response_json(case.api.get(&path, Some(case.writer)).await, 503).await;
    assert!(
        accounting::location(pool, uuid(&case.imported["location_id"]))
            .await
            .is_err()
    );
}
