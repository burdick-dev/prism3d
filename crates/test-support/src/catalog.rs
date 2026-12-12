//! The test catalog: a `catalog.sqlite.gz` with the published schema and a few rows, and the
//! `manifest.json` that names its sha256, in a folder laid out as the image lays it out (ADR 0018).

use std::path::Path;
use std::path::PathBuf;
use std::sync::OnceLock;

/// The schema the filament service reads, exactly as the catalog publishes it.
pub const SCHEMA: &str = include_str!("../../filament/src/catalog/schema.sql");
/// The test catalog's rows.
pub const ROWS: &str = include_str!("../catalog.sql");
/// The version its `manifest.json` names.
pub const VERSION: &str = "2026.12.12.1";

/// A folder holding the test catalog's `catalog.sqlite.gz` and `manifest.json`, written once for each
/// test program. The service only reads it.
pub fn catalog() -> &'static Path {
    static FOLDER: OnceLock<PathBuf> = OnceLock::new();
    FOLDER.get_or_init(|| {
        let folder = std::env::temp_dir().join(format!(
            "prism3d-test-catalog-{}-{}",
            std::process::id(),
            crate::one_time_password()
        ));
        write(&folder, SCHEMA, ROWS);
        folder
    })
}

/// Writes a catalog folder from a schema and rows, for a test that needs a catalog of its own.
pub fn write(folder: &Path, schema: &str, rows: &str) {
    std::fs::create_dir_all(folder).expect("catalog folder");
    let path = folder.join("catalog.sqlite");
    let _ = std::fs::remove_file(&path);
    let db = rusqlite::Connection::open(&path).expect("catalog.sqlite");
    db.execute_batch(schema).expect("catalog schema");
    db.execute_batch(rows).expect("catalog rows");
    drop(db);
    let plain = std::fs::read(&path).expect("catalog.sqlite");
    std::fs::remove_file(&path).expect("catalog.sqlite");
    pack(folder, &plain);
}

/// Writes `plain` as the folder's `catalog.sqlite.gz`, with a `manifest.json` that names its
/// sha256, as the published catalog does.
pub fn pack(folder: &Path, plain: &[u8]) {
    use std::io::Write;

    use sha2::Digest;

    std::fs::create_dir_all(folder).expect("catalog folder");
    let mut packer = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    packer.write_all(plain).expect("gzip");
    let packed = packer.finish().expect("gzip");
    let sha256: String = sha2::Sha256::digest(&packed)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    std::fs::write(folder.join("catalog.sqlite.gz"), packed).expect("catalog.sqlite.gz");
    std::fs::write(
        folder.join("manifest.json"),
        format!(
            r#"{{"version": "{VERSION}", "license": "MIT", "files": {{"catalog.sqlite.gz": "{sha256}"}}}}"#
        ),
    )
    .expect("manifest.json");
}
