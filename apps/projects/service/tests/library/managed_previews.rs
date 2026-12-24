use prism3d_storage::registry::LocalRegistry;
use sha2::{Digest, Sha256};
use sqlx::sqlite::SqlitePoolOptions;

use super::*;

const MODEL: &str = r#"<model xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02" unit="millimeter">
<resources><object id="1" type="model"><mesh><vertices>
<vertex x="0" y="0" z="0"/><vertex x="3" y="0" z="0"/><vertex x="0" y="5" z="0"/>
</vertices><triangles><triangle v1="0" v2="1" v3="2"/></triangles></mesh></object></resources>
<build><item objectid="1" transform="1 0 0 0 1 0 0 0 1 7 11 0"/></build>
</model>"#;
const RELATIONSHIPS: &str = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="model" Type="http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel" Target="/3D/main.model"/>
</Relationships>"#;

struct LocalLibrary {
    api: Api,
    root: tempfile::TempDir,
    location: Uuid,
    writer: Uuid,
}

impl LocalLibrary {
    async fn start() -> Self {
        let root = tempfile::tempdir().unwrap();
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        let registry = LocalRegistry::sqlite(
            pool,
            [("Library".into(), root.path().canonicalize().unwrap())].into(),
        )
        .await
        .unwrap();
        let location = registry.register("Library", "Local").await.unwrap().id;
        let managed = project_service::ManagedStorage::from_registry(
            Uuid::new_v4(),
            Arc::new(registry),
            location,
        );
        Self {
            api: Api::start(Config::default().with_managed_storage(managed)).await,
            root,
            location: location.into(),
            writer: Uuid::new_v4(),
        }
    }

    async fn save(&self, bytes: Vec<u8>) -> Value {
        save(&self.api, self.writer, self.location, bytes).await
    }
}

async fn save(api: &Api, writer: Uuid, location: Uuid, bytes: Vec<u8>) -> Value {
    let upload =
        form(Uuid::new_v4(), "café print", SOURCE, bytes).text("location_id", location.to_string());
    let saved = response_json(api.import(writer, upload).await, 201).await;
    assert_eq!(saved["location_id"], location.to_string());
    saved
}

fn package(parts: &[(&str, &[u8])]) -> Vec<u8> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    for &(path, bytes) in parts {
        zip.start_file(path, SimpleFileOptions::default()).unwrap();
        zip.write_all(bytes).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

async fn object_id(api: &Api, location: Uuid, bytes: &[u8]) -> Uuid {
    owner_sql!(
        api.pool(),
        sqlx::query_scalar(
            "select object_id from project_managed_objects where location_id=$1 and digest=$2",
        )
        .bind(location)
        .bind(Sha256::digest(bytes).as_slice()),
        fetch_one
    )
    .unwrap()
}

async fn assert_preview(response: Response, content_type: &str, bytes: &[u8]) {
    assert_eq!(response.status(), 200);
    assert_eq!(response.headers()["content-type"], content_type);
    assert_eq!(response.headers()["cache-control"], "private, no-store");
    assert_eq!(response.bytes().await.unwrap(), bytes);
}

#[tokio::test]
async fn a_managed_local_cover_requires_its_saved_object_reference() {
    let f = LocalLibrary::start().await;
    let archive = presentation::rich_fixture();
    let mut image = Vec::new();
    ZipArchive::new(Cursor::new(&archive))
        .unwrap()
        .by_name("Auxiliaries/Model Pictures/cover.png")
        .unwrap()
        .read_to_end(&mut image)
        .unwrap();
    let saved = f.save(archive).await;
    let detail = format!("/{}", project_id(&saved));
    let cover = format!("{detail}/cover");
    assert_preview(f.api.get(&cover, Some(f.writer)).await, "image/png", &image).await;

    // The bytes still exist in Storage, but Projects has lost the reference
    // that binds this revision's cover to them.
    let object = object_id(&f.api, f.location, &image).await;
    let removed = owner_sql!(
        f.api.pool(),
        sqlx::query("update project_managed_objects set object_id=null where object_id=$1")
            .bind(object),
        execute
    )
    .unwrap();
    assert_eq!(removed, 1);
    response_json(f.api.get(&cover, Some(f.writer)).await, 503).await;

    let rebuilt = format!(
        "{detail}/revisions/{}/download",
        saved["revision_id"].as_str().unwrap()
    );
    response_json(f.api.get(&rebuilt, Some(f.writer)).await, 503).await;
}

#[tokio::test]
async fn a_managed_rustfs_mesh_never_returns_replacement_geometry() {
    let f = managed_s3::Fixture::start().await;
    let archive = package(&[
        ("[Content_Types].xml", b"<Types/>"),
        ("_rels/.rels", RELATIONSHIPS.as_bytes()),
        ("3D/main.model", MODEL.as_bytes()),
    ]);
    let saved = save(&f.api, f.writer, f.location, archive).await;
    let mesh = format!(
        "/{}/revisions/{}/mesh",
        project_id(&saved),
        saved["revision_id"].as_str().unwrap(),
    );
    let expected: Vec<u8> = [7.0_f32, 11., 0., 10., 11., 0., 7., 16., 0.]
        .into_iter()
        .flat_map(f32::to_le_bytes)
        .collect();
    assert_preview(
        f.api.get(&mesh, Some(f.writer)).await,
        "application/octet-stream",
        &expected,
    )
    .await;

    let object = object_id(&f.api, f.location, MODEL.as_bytes()).await;
    let listing = f
        .storage
        .s3
        .list_objects_v2()
        .bucket(&f.storage.bucket)
        .prefix("objects/")
        .send()
        .await
        .unwrap();
    let key = listing
        .contents()
        .iter()
        .filter_map(|entry| entry.key())
        .find(|key| {
            key.rsplit('/')
                .next()
                .and_then(|name| Uuid::parse_str(name).ok())
                == Some(object)
        })
        .unwrap();
    // Still valid XML, still the same length, but translated to a different location.
    let changed = MODEL.replace("7 11 0", "8 11 0");
    overwrite_blob(&f.storage, key, ByteStream::from(changed.into_bytes())).await;
    response_json(f.api.get(&mesh, Some(f.writer)).await, 503).await;
}

#[tokio::test]
async fn a_legacy_managed_project_selects_the_linked_model_and_recovers_its_preview() {
    let f = LocalLibrary::start().await;
    let linked = format!(
        r#"<model><metadata name="Title">Linked bracket</metadata><!--{}--><metadata name="License">Outside preview</metadata><resources/><build/></model>"#,
        "x".repeat(384 * 1024),
    );
    let saved = f
        .save(package(&[
            ("[Content_Types].xml", b"<Types/>"),
            ("_rels/.rels", RELATIONSHIPS.as_bytes()),
            ("3D/main.model", linked.as_bytes()),
            (
                "3D/3dmodel.model",
                br#"<model><metadata name="Title">Unlinked model</metadata></model>"#,
            ),
        ]))
        .await;
    presentation::remove_projection(&f.api, &saved).await;

    let detail = format!("/{}", project_id(&saved));
    let recovered = response_json(f.api.get(&detail, Some(f.writer)).await, 200).await;
    assert_eq!(recovered["revision_id"], saved["revision_id"]);
    assert_eq!(recovered["title"], "Linked bracket");
    assert!(recovered["license"].is_null());
    assert!(recovered["details"]["file_size"].is_null());
    let listed = response_json(f.api.get("", Some(f.writer)).await, 200).await;
    assert_eq!(listed["projects"][0], recovered);
}

#[tokio::test]
async fn a_legacy_managed_project_can_recover_without_an_oversized_relationships_object() {
    let f = LocalLibrary::start().await;
    let relationships = format!("{}{}", " ".repeat(72 * 1024), RELATIONSHIPS);
    let saved = f
        .save(package(&[
            ("[Content_Types].xml", b"<Types/>"),
            ("_rels/.rels", relationships.as_bytes()),
            (
                "3D/3dmodel.model",
                br#"<model><metadata name="Title">Default bracket</metadata></model>"#,
            ),
        ]))
        .await;
    let object = object_id(&f.api, f.location, relationships.as_bytes()).await;
    tokio::fs::remove_file(f.root.path().join(format!(".prism3d-stage-{object}")))
        .await
        .unwrap();
    presentation::remove_projection(&f.api, &saved).await;

    // The catalog still knows the object is oversized. A backfill should
    // skip it without opening it and use the conventional root model instead.
    let detail = format!("/{}", project_id(&saved));
    let recovered = response_json(f.api.get(&detail, Some(f.writer)).await, 200).await;
    assert_eq!(recovered["revision_id"], saved["revision_id"]);
    assert_eq!(recovered["title"], "Default bracket");
}
