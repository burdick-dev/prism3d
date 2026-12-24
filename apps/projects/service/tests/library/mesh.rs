use super::*;
use revisions::{Library, upload};

const LINKS: &str = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="model" Type="http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel" Target="/3D/3dmodel.model"/>
</Relationships>"#;

// Geometry from the workshop clip in e2e/projects-import.spec.ts.
const CLIP: &str = r#"<model xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02" unit="millimeter">
<metadata name="Title">Workshop cable clip</metadata>
<metadata name="Description">&lt;p&gt;Use the wide opening for braided cables.&lt;/p&gt;</metadata>
<resources><object id="1" type="model"><mesh><vertices>
<vertex x="0" y="0" z="0"/><vertex x="10" y="0" z="0"/><vertex x="0" y="10" z="0"/><vertex x="0" y="0" z="10"/>
</vertices><triangles>
<triangle v1="0" v2="2" v3="1"/><triangle v1="0" v2="1" v3="3"/>
<triangle v1="1" v2="2" v3="3"/><triangle v1="2" v2="0" v3="3"/>
</triangles></mesh></object></resources>
<build><item objectid="1" transform="1 0 0 0 1 0 0 0 1 20 30 0"/></build>
</model>"#;

fn package(links: &str, model: &str, more: &[(&str, &str)]) -> Vec<u8> {
    let parts = [
        ("[Content_Types].xml", "<Types/>"),
        ("_rels/.rels", links),
        ("3D/3dmodel.model", model),
    ];
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    for &(path, bytes) in parts.iter().chain(more) {
        zip.start_file(path, SimpleFileOptions::default()).unwrap();
        zip.write_all(bytes.as_bytes()).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

async fn save(case: &Library, name: &str, file: &[u8]) -> String {
    let saved = case
        .save(upload(Uuid::new_v4(), name, file, None), 201)
        .await;
    let revision = saved["revision_id"].as_str().unwrap();
    format!("/{}/revisions/{revision}/mesh", case.id)
}

#[tokio::test]
async fn only_members_can_preview_the_named_revision_as_little_endian_triangles() {
    let storage = Rustfs::start().await;
    let case = Library::start(&storage).await;
    let path = save(&case, "clip.3mf", &package(LINKS, CLIP, &[])).await;
    let reader = Uuid::new_v4();
    response_json(case.api.get(&path, None).await, 401).await;
    response_json(case.api.get(&path, Some(reader)).await, 404).await;
    let wrong = path.replace(&case.id.to_string(), &Uuid::new_v4().to_string());
    response_json(case.api.get(&wrong, Some(case.writer)).await, 404).await;
    owner_sql!(
        case.api.pool(),
        sqlx::query(
            "insert into project_members (project_id, profile_id, access) values ($1,$2,'read')",
        )
        .bind(case.id)
        .bind(reader),
        execute
    )
    .unwrap();

    let a = [20_f32, 30., 0.];
    let b = [30., 30., 0.];
    let c = [20., 40., 0.];
    let d = [20., 30., 10.];
    let expected: Vec<_> = [a, c, b, a, b, d, b, c, d, c, a, d]
        .into_iter()
        .flatten()
        .flat_map(f32::to_le_bytes)
        .collect();
    for member in [case.writer, reader] {
        let response = case.api.get(&path, Some(member)).await;
        assert_eq!(response.status(), 200);
        assert_eq!(response.headers()["cache-control"], "private, no-store");
        assert_eq!(
            response.headers()["content-type"],
            "application/octet-stream"
        );
        assert_eq!(response.headers()["x-content-type-options"], "nosniff");
        assert_eq!(response.bytes().await.unwrap(), expected);
    }

    // A readable gzip of the right size is still not the saved geometry.
    let mut gzip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    gzip.write_all(CLIP.replace("20 30", "50 30").as_bytes())
        .unwrap();
    overwrite_blob(
        &storage,
        &blob_key(CLIP.as_bytes()),
        ByteStream::from(gzip.finish().unwrap()),
    )
    .await;
    response_json(case.api.get(&path, Some(reader)).await, 503).await;
}

#[tokio::test]
async fn unsupported_packages_and_non_packages_stay_downloadable_without_a_preview() {
    let storage = Rustfs::start().await;
    let case = Library::start(&storage).await;
    let external = LINKS.replace("Target=", "TargetMode=\"External\" Target=");
    for (name, bytes) in [
        ("invalid.3mf", package(LINKS, "<model/>", &[])),
        (
            "multiple.3mf",
            package(LINKS, CLIP, &[("3D/other.model", CLIP)]),
        ),
        ("external.3mf", package(&external, CLIP, &[])),
        ("missing.3mf", package("<Relationships/>", CLIP, &[])),
        (
            "mismatch.3mf",
            package(&LINKS.replace("3dmodel.model", "other.model"), CLIP, &[]),
        ),
        (
            "malformed.3mf",
            package(LINKS, &CLIP.replace("v3=\"3\"", "v3=\"5\""), &[]),
        ),
        (
            "wrong.3mf",
            package(&LINKS.replace("/3D/", "https://example.test/"), CLIP, &[]),
        ),
        (
            "related.3mf",
            package(LINKS, CLIP, &[("3D/_rels/3dmodel.model.rels", &external)]),
        ),
        ("anything.obj", CLIP.as_bytes().to_vec()),
    ] {
        let path = save(&case, name, &bytes).await;
        response_json(case.api.get(&path, Some(case.writer)).await, 422).await;
        let original = path.replace("/mesh", "/original");
        let response = case.api.get(&original, Some(case.writer)).await;
        assert_eq!(response.bytes().await.unwrap(), bytes);
    }
}

#[tokio::test]
async fn preview_limits_apply_to_source_and_instanced_geometry_without_truncation() {
    let storage = Rustfs::start().await;
    let case = Library::start(&storage).await;
    let item = r#"<item objectid="1"/>"#;
    let triangle = r#"<triangle v1="0" v2="2" v3="1"/>"#;
    let limit = CLIP.replace(triangle, &triangle.repeat(49_997));
    let at_limit = package(LINKS, &limit, &[]);
    let path = save(&case, "limit.3mf", &at_limit).await;
    let response = case.api.get(&path, Some(case.writer)).await;
    assert_eq!(response.status(), 200);
    assert_eq!(response.bytes().await.unwrap().len(), 50_000 * 36);

    let over = limit.replace("</triangles>", &format!("{triangle}</triangles>"));
    let huge = format!("{}{CLIP}", " ".repeat(12 * 1024 * 1024));
    for (name, contents) in [
        ("source.3mf", over),
        (
            "instances.3mf",
            limit.replace("</build>", &format!("{item}</build>")),
        ),
        ("large.3mf", huge),
    ] {
        let path = save(&case, name, &package(LINKS, &contents, &[])).await;
        response_json(case.api.get(&path, Some(case.writer)).await, 422).await;
    }
}

#[tokio::test]
async fn the_manifest_is_verified_before_reading_preview_parts() {
    let storage = Rustfs::start().await;
    let api = Api::start(storage.config()).await;
    let writer = Uuid::new_v4();
    let request = form(Uuid::new_v4(), "Clip", SOURCE, package(LINKS, CLIP, &[]));
    let project = response_json(api.import(writer, request).await, 201).await;
    let revision = revisions::uuid(&project["revision_id"]);
    let path = format!("/{}/revisions/{revision}/mesh", project_id(&project));
    assert_eq!(api.get(&path, Some(writer)).await.status(), 200);
    owner_sql!(
        api.pool(),
        sqlx::query("update project_file_revisions set manifest_sha256 = $1 where id = $2")
            .bind(&[0u8; 32][..])
            .bind(revision),
        execute
    )
    .unwrap();
    response_json(api.get(&path, Some(writer)).await, 503).await;
}
