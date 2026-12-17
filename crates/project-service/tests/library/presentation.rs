use super::*;

const BRAVE_PREVIEW: &str = "https://imgs.search.brave.com/example-preview";
const IMAGE: &str = "89504e470d0a1a0a0000000d49484452000000010000000108060000001f15c4890000000d49444154789c63d09d16ff1f0004380222fe06365c0000000049454e44ae426082";

fn rich_fixture() -> Vec<u8> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default();
    for &(path, bytes) in PARTS {
        let bytes = match path {
            "3D/model.model" => {
                r#"<model xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02">
    <metadata name="Title">Embedded chameleon</metadata>
    <metadata name="Designer">Embedded designer</metadata>
    <metadata name="License">Embedded license</metadata>
    <metadata name="ProfileTitle">Large and small</metadata>
    <metadata name="Description">&lt;p&gt;Printing notes&lt;/p&gt;</metadata>
    <resources/><build/>
</model>"#
            }
            "_rels/.rels" => {
                r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="model" Type="http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel" Target="/3D/model.model"/>
</Relationships>"#
            }
            _ => bytes,
        };
        zip.start_file(path, options).unwrap();
        zip.write_all(bytes.as_bytes()).unwrap();
    }
    zip.start_file("Auxiliaries/Model Pictures/cover.png", options)
        .unwrap();
    zip.write_all(&hex::decode(IMAGE).unwrap()).unwrap();
    for index in 1..=2 {
        zip.start_file(format!("Metadata/plate_{index}.json"), options)
            .unwrap();
        zip.write_all(br#"{"bbox_objects":[]}"#).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

#[tokio::test]
async fn the_library_reads_embedded_details_and_keeps_the_cover_private() {
    let storage = Rustfs::start().await;
    let api = Api::start(storage.config(BUCKET)).await;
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
async fn library_uses_selected_search_text_as_fallback_without_loading_the_listing() {
    let storage = Rustfs::start().await;
    let api = Api::start(storage.config(BUCKET)).await;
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
    let api = Api::start(storage.config(BUCKET)).await;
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
        .bucket(BUCKET)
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
    let api = Api::start(storage.config(BUCKET)).await;
    let profile = Uuid::new_v4();
    let upload = form(Uuid::new_v4(), "café print", SOURCE, rich_fixture())
        .text("creator", "Workshop attribution");
    let saved = response_json(api.import(profile, upload).await, 201).await;
    assert_eq!(saved["title"], "café print");
    assert_eq!(saved["creator"], "Workshop attribution");
    let revision = Uuid::parse_str(saved["revision_id"].as_str().unwrap()).unwrap();
    sqlx::query("delete from project_revision_presentations where revision_id = $1")
        .bind(revision)
        .execute(api.pool())
        .await
        .unwrap();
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
