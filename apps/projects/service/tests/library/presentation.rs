use super::*;

const BRAVE_PREVIEW: &str = "https://imgs.search.brave.com/example-preview";
const IMAGE: &str = "89504e470d0a1a0a0000000d49484452000000010000000108060000001f15c4890000000d49444154789c63d09d16ff1f0004380222fe06365c0000000049454e44ae426082";
const ROOT_MODEL_START: &[u8] =
    br#"<model xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02">
    <metadata name="Title">Embedded chameleon</metadata>
    <metadata name="Designer">Embedded designer</metadata>
    <metadata name="License">Embedded license</metadata>
    <metadata name="ProfileTitle">Large and small</metadata>
    <metadata name="Description">&lt;p&gt;Printing notes&lt;/p&gt;</metadata>
    <resources><!--"#;
const MODEL_RELATIONSHIP: &[u8] = br#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="model" Type="http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel" Target="/3D/model.model"/>
</Relationships>"#;

pub(super) fn rich_fixture() -> Vec<u8> {
    rich_fixture_with_model_tail(&[])
}

fn rich_fixture_with_model_tail(tail: &[u8]) -> Vec<u8> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default();
    let image = hex::decode(IMAGE).unwrap();
    let plate = br#"{"bbox_objects":[]}"#;
    let parts: &[(&str, &[u8])] = &[
        ("[Content_Types].xml", b"<Types/>"),
        ("_rels/.rels", MODEL_RELATIONSHIP),
        ("Auxiliaries/Model Pictures/cover.png", &image),
        ("Metadata/plate_1.json", plate),
        ("Metadata/plate_2.json", plate),
    ];
    for &(path, bytes) in parts {
        zip.start_file(path, options).unwrap();
        zip.write_all(bytes).unwrap();
    }
    zip.start_file("3D/model.model", options).unwrap();
    zip.write_all(ROOT_MODEL_START).unwrap();
    zip.write_all(tail).unwrap();
    zip.write_all(b"--></resources><build/></model>").unwrap();
    zip.finish().unwrap().into_inner()
}

#[tokio::test]
async fn the_library_reads_embedded_details_and_keeps_the_cover_private() {
    let storage = Rustfs::start().await;
    let api = Api::start(storage.config()).await;
    let profile = Uuid::new_v4();
    let file = rich_fixture();
    let size = file.len();
    let upload = form(Uuid::new_v4(), "", SOURCE, file)
        .text("search_title", "Indexed title")
        .text("search_snippet", "Indexed snippet")
        .text("search_thumbnail_url", BRAVE_PREVIEW);
    let saved = response_json(api.import(profile, upload).await, 201).await;
    assert_eq!(saved["title"], "Embedded chameleon");
    assert_eq!(saved["creator"], "Embedded designer");
    assert_eq!(saved["license"], "Embedded license");
    assert_eq!(saved["details"]["description"], "Printing notes");
    assert_eq!(saved["details"]["profile_title"], "Large and small");
    assert_eq!(saved["details"]["plate_count"], 2);
    assert_eq!(saved["details"]["file_size"], size);
    assert_eq!(saved["details"]["has_cover"], true);
    assert_eq!(saved["discovery"]["snippet"], "Indexed snippet");
    assert_eq!(saved["discovery"]["thumbnail_url"], BRAVE_PREVIEW);
    let detail = format!("/{}", saved["id"].as_str().unwrap());
    let path = format!("{detail}/project.json");
    let manifest = response_json(api.get(&path, Some(profile)).await, 200).await;
    for field in ["title", "creator", "license", "source_url"] {
        assert_eq!(manifest[field], saved[field]);
    }
    let list = response_json(api.get("", Some(profile)).await, 200).await;
    assert_eq!(list["projects"][0], saved);
    assert_eq!(
        response_json(api.get(&detail, Some(profile)).await, 200).await,
        saved
    );
    let cover = format!("{detail}/cover");
    response_json(api.get(&cover, None).await, 401).await;
    response_json(api.get(&cover, Some(Uuid::new_v4())).await, 404).await;
    let image = api.get(&cover, Some(profile)).await;
    assert_eq!(image.status(), 200);
    assert_eq!(image.headers()["content-type"], "image/png");
    assert_eq!(image.headers()["x-content-type-options"], "nosniff");
    assert_eq!(image.headers()["cache-control"], "private, no-store");
    assert_eq!(image.bytes().await.unwrap(), hex::decode(IMAGE).unwrap());
}

#[tokio::test]
async fn saved_descriptions_do_not_show_escaped_spacing() {
    let storage = Rustfs::start().await;
    let api = Api::start(storage.config()).await;
    let profile = Uuid::new_v4();
    let upload = form(Uuid::new_v4(), "", SOURCE, rich_fixture());
    let saved = response_json(api.import(profile, upload).await, 201).await;
    let revision = Uuid::parse_str(saved["revision_id"].as_str().unwrap()).unwrap();
    let update = if api.pool().postgres().is_some() {
        "update project_revision_presentations
         set embedded = jsonb_set(embedded, '{description}', to_jsonb($1::text))
         where revision_id = $2"
    } else {
        "update project_revision_presentations
         set embedded = json_set(embedded, '$.description', $1)
         where revision_id = $2"
    };
    owner_sql!(
        api.pool(),
        sqlx::query(update)
            .bind("&nbsp;\n\nPrinting&nbsp;notes\n\n&nbsp;\n\nKeep <example> as text.\n\n&nbsp;")
            .bind(revision),
        execute
    )
    .unwrap();

    let expected = "Printing notes\n\nKeep <example> as text.";
    let detail = format!("/{}", saved["id"].as_str().unwrap());
    let response = response_json(api.get(&detail, Some(profile)).await, 200).await;
    assert_eq!(response["details"]["description"], expected);
    let list = response_json(api.get("", Some(profile)).await, 200).await;
    assert_eq!(list["projects"][0]["details"]["description"], expected);
}

#[tokio::test]
async fn library_uses_selected_search_text_as_fallback_without_loading_the_listing() {
    let storage = Rustfs::start().await;
    let api = Api::start(storage.config()).await;
    let profile = Uuid::new_v4();
    let upload = form(Uuid::new_v4(), "", SOURCE, fixture())
        .text("search_title", "Indexed model name")
        .text("search_snippet", "Indexed short description")
        .text("search_thumbnail_url", "http://127.0.0.1/preview.png");
    let saved = response_json(api.import(profile, upload).await, 201).await;
    assert_eq!(saved["title"], "Indexed model name");
    assert_eq!(saved["discovery"]["snippet"], "Indexed short description");
    assert!(saved["discovery"]["thumbnail_url"].is_null());
    assert_eq!(saved["details"]["has_cover"], false);
    let cover = format!("/{}/cover", saved["id"].as_str().unwrap());
    response_json(api.get(&cover, Some(profile)).await, 404).await;
    let without_metadata = form(Uuid::new_v4(), " \t ", SOURCE, fixture());
    let saved = response_json(api.import(profile, without_metadata).await, 201).await;
    assert_eq!(saved["title"], "café print");
    assert!(saved["discovery"].is_null());
}

#[tokio::test]
async fn a_changed_cover_blob_is_not_served_as_the_projects_image() {
    let storage = Rustfs::start().await;
    let api = Api::start(storage.config()).await;
    let profile = Uuid::new_v4();
    let upload = form(Uuid::new_v4(), "", SOURCE, rich_fixture());
    let saved = response_json(api.import(profile, upload).await, 201).await;
    assert_eq!(saved["details"]["has_cover"], true);
    use sha2::{Digest, Sha256};
    let mut gzip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    let mut different_image = hex::decode(IMAGE).unwrap();
    let end = different_image.len() - 1;
    different_image[end] ^= 1;
    gzip.write_all(&different_image).unwrap();
    storage
        .s3
        .put_object()
        .bucket(&storage.bucket)
        .key(format!(
            "parts/sha256/{}",
            hex::encode(Sha256::digest(hex::decode(IMAGE).unwrap()))
        ))
        .body(ByteStream::from(gzip.finish().unwrap()))
        .send()
        .await
        .unwrap();
    let cover = format!("/{}/cover", saved["id"].as_str().unwrap());
    response_json(api.get(&cover, Some(profile)).await, 503).await;
}

#[tokio::test]
async fn opening_an_older_project_recovers_the_cover_without_reimporting_the_file() {
    let storage = Rustfs::start().await;
    let api = Api::start(storage.config()).await;
    let profile = Uuid::new_v4();
    let upload = form(Uuid::new_v4(), "café print", SOURCE, rich_fixture())
        .text("creator", "Workshop attribution");
    let saved = response_json(api.import(profile, upload).await, 201).await;
    assert_eq!(saved["title"], "café print");
    assert_eq!(saved["creator"], "Workshop attribution");
    remove_projection(&api, &saved).await;
    let detail = format!("/{}", saved["id"].as_str().unwrap());
    let upgraded = response_json(api.get(&detail, Some(profile)).await, 200).await;
    assert_eq!(upgraded["title"], "Embedded chameleon");
    assert_eq!(upgraded["creator"], "Workshop attribution");
    assert_eq!(upgraded["revision_id"], saved["revision_id"]);
    assert_eq!(upgraded["details"]["has_cover"], true);
    assert!(upgraded["details"]["file_size"].is_null());
    let list = response_json(api.get("", Some(profile)).await, 200).await;
    assert_eq!(list["projects"][0], upgraded);
}

#[tokio::test]
async fn a_large_older_model_is_enriched_from_its_prefix() {
    let storage = Rustfs::start().await;
    let api = Api::start(storage.config()).await;
    let profile = Uuid::new_v4();
    let archive = rich_fixture_with_model_tail(&model_tail());
    let upload = form(Uuid::new_v4(), "café print", SOURCE, archive);
    let saved = response_json(api.import(profile, upload).await, 201).await;
    let objects = storage
        .s3
        .list_objects_v2()
        .bucket(&storage.bucket)
        .prefix("parts/sha256/")
        .send()
        .await
        .unwrap();
    assert!(
        objects
            .contents()
            .iter()
            .any(|part| part.size().unwrap() > 4_718_592)
    );
    remove_projection(&api, &saved).await;
    let detail = format!("/{}", saved["id"].as_str().unwrap());
    let upgraded = response_json(api.get(&detail, Some(profile)).await, 200).await;
    assert_eq!(upgraded["title"], "Embedded chameleon");
    assert_eq!(upgraded["creator"], "Embedded designer");
    assert_eq!(upgraded["license"], "Embedded license");
    assert_eq!(upgraded["details"]["description"], "Printing notes");
}

fn model_tail() -> Vec<u8> {
    let alphabet = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
    let mut seed = 0x12345678_u32;
    (0..8 * 1024 * 1024)
        .map(|_| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            alphabet[seed as usize % alphabet.len()]
        })
        .collect()
}

#[tokio::test]
async fn a_slow_legacy_read_finishes_after_the_detail_returns_without_starting_twice() {
    let storage = Rustfs::start().await;
    let (endpoint, relay, blocked, resume) =
        settings::gated_rustfs_relay(storage.server.endpoint.clone(), reqwest::Method::GET).await;
    let api = Api::start(storage.config_at(&endpoint)).await;
    let profile = Uuid::new_v4();
    let upload = form(Uuid::new_v4(), "café print", SOURCE, rich_fixture());
    let saved = response_json(api.import(profile, upload).await, 201).await;
    remove_projection(&api, &saved).await;
    let detail = format!("/{}", saved["id"].as_str().unwrap());
    let (response, ()) = tokio::join!(api.get(&detail, Some(profile)), async {
        tokio::time::timeout(Duration::from_secs(5), blocked.notified())
            .await
            .unwrap();
    });
    let incomplete = response_json(response, 200).await;
    assert!(incomplete["details"].is_null());
    assert_eq!(incomplete["details_pending"], true);
    let opened_again = response_json(api.get(&detail, Some(profile)).await, 200).await;
    assert!(
        opened_again["details"].is_null(),
        "a second open started a duplicate read"
    );
    assert_eq!(opened_again["details_pending"], true);
    resume.notify_one();
    let enriched = wait_for_projection(&api, profile).await;
    assert_eq!(enriched["title"], "Embedded chameleon");
    assert_eq!(enriched["details"]["has_cover"], true);
    assert_eq!(
        response_json(api.get(&detail, Some(profile)).await, 200).await,
        enriched,
        "completed details no longer ask the client to poll"
    );
    relay.abort();
}

async fn wait_for_projection(api: &Api, profile: Uuid) -> Value {
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let list = response_json(api.get("", Some(profile)).await, 200).await;
            if list["projects"][0]["details"]["has_cover"] == true {
                return list["projects"][0].clone();
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("the pending backfill should publish without another detail request")
}

pub(super) async fn remove_projection(api: &Api, project: &Value) {
    let revision = Uuid::parse_str(project["revision_id"].as_str().unwrap()).unwrap();
    owner_sql!(
        api.pool(),
        sqlx::query("delete from project_revision_presentations where revision_id = $1")
            .bind(revision),
        execute
    )
    .unwrap();
}
