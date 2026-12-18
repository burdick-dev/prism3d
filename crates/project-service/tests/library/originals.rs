use super::*;
use sha2::{Digest, Sha256};

pub(super) fn metadata(bytes: &[u8]) -> Value {
    json!({
        "file_name": FILE_NAME,
        "size": bytes.len(),
        "sha256": hex::encode(Sha256::digest(bytes)),
    })
}

fn path(project: &Value) -> String {
    format!(
        "/{}/revisions/{}/original",
        project["id"].as_str().unwrap(),
        project["revision_id"].as_str().unwrap()
    )
}

pub(super) async fn download(api: &Api, profile: Uuid, project: &Value) -> Response {
    api.get(&path(project), Some(profile)).await
}

pub(super) async fn assert_bytes(api: &Api, profile: Uuid, project: &Value, bytes: &[u8]) {
    assert_eq!(project["original"], metadata(bytes));
    let response = download(api, profile, project).await;
    assert_eq!(response.status(), 200);
    let headers = response.headers();
    assert_eq!(headers["content-type"], "model/3mf");
    assert_eq!(headers["cache-control"], "private, no-store");
    assert_eq!(headers["x-content-type-options"], "nosniff");
    assert_eq!(response.content_length(), Some(bytes.len() as u64));
    assert!(
        headers["content-disposition"]
            .to_str()
            .unwrap()
            .contains("filename*=UTF-8''caf%C3%A9%20print.3mf")
    );
    assert_eq!(response.bytes().await.unwrap(), bytes);
}

#[tokio::test]
async fn archives_with_identical_parts_keep_their_own_private_originals() {
    let storage = Rustfs::start().await;
    let api = Api::start(storage.config(BUCKET)).await;
    let profile = Uuid::new_v4();
    let receipt = Uuid::new_v4();
    let mut zip = ZipWriter::new_append(Cursor::new(fixture())).unwrap();
    zip.set_comment("An archive comment that a rebuild cannot recover")
        .unwrap();
    let bytes = zip.finish().unwrap().into_inner();
    let upload = form(receipt, "First", SOURCE, bytes.clone());
    let first = response_json(api.import(profile, upload).await, 201).await;
    assert_bytes(&api, profile, &first, &bytes).await;
    let retry = form(receipt, "Must not replace the original", SOURCE, fixture());
    assert_eq!(
        response_json(api.import(profile, retry).await, 200).await,
        first
    );
    let other = form(Uuid::new_v4(), "Second", SOURCE, fixture());
    let second = response_json(api.import(profile, other).await, 201).await;
    assert_bytes(&api, profile, &second, &fixture()).await;
    let original = path(&first);
    response_json(api.get(&original, None).await, 401).await;
    response_json(api.get(&original, Some(Uuid::new_v4())).await, 404).await;
    response_json(
        api.get("/bad/revisions/id/original", Some(profile)).await,
        404,
    )
    .await;
    let mut wrong_project = first.clone();
    wrong_project["id"] = second["id"].clone();
    response_json(download(&api, profile, &wrong_project).await, 404).await;
    // The mutable display name never determines the original download name.
    sqlx::query("update project_files set file_name='renamed.3mf'")
        .execute(api.pool())
        .await
        .unwrap();
    let detail = format!("/{}", first["id"].as_str().unwrap());
    let renamed = response_json(api.get(&detail, Some(profile)).await, 200).await;
    assert_eq!(renamed["file_name"], "renamed.3mf");
    assert_bytes(&api, profile, &renamed, &bytes).await;
    let objects = storage
        .s3
        .list_objects_v2()
        .bucket(BUCKET)
        .send()
        .await
        .unwrap();
    assert_eq!(
        objects.contents().len(),
        6,
        "four shared parts, two originals"
    );
}

#[tokio::test]
async fn damaged_original_is_not_served_reused_or_replaced_with_a_rebuild() {
    let storage = Rustfs::start().await;
    let api = Api::start(storage.config(BUCKET)).await;
    let profile = Uuid::new_v4();
    let upload = || form(Uuid::new_v4(), "First", SOURCE, fixture());
    let project = response_json(api.import(profile, upload()).await, 201).await;
    let key = format!("parts/sha256/{}", hex::encode(Sha256::digest(fixture())));
    let mut gzip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    gzip.write_all(&vec![0; fixture().len()]).unwrap();
    storage
        .s3
        .put_object()
        .bucket(BUCKET)
        .key(key)
        .body(ByteStream::from(gzip.finish().unwrap()))
        .send()
        .await
        .unwrap();
    response_json(download(&api, profile, &project).await, 503).await;
    response_json(api.import(profile, upload()).await, 503).await;
    let list = response_json(api.get("", Some(profile)).await, 200).await;
    assert_eq!(list["projects"], json!([project]));
    let rebuilt = path(&project).replace("/original", "/download");
    assert_roundtrip(api.get(&rebuilt, Some(profile)).await).await;
}
