//! The codec stores package parts, not an opaque archive or rewritten geometry.

use std::io::{Cursor, Read, Write};

use project_service::three_mf::{Error, Limits, Manifest, rebuild, stage};
use sha2::{Digest, Sha256};
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

const MODEL: &str = "3D/3dmodel.model";
const OBJECT: &str = "3D/Objects/object_2.model";
const PACKAGING: &[(&str, &[u8])] = &[
    ("[Content_Types].xml", b"<Types/>"),
    ("_rels/.rels", b"<Relationships/>"),
];

fn archive(parts: &[(&str, &[u8])]) -> Cursor<Vec<u8>> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    zip.add_directory("Metadata/", SimpleFileOptions::default())
        .unwrap();
    for (name, content) in PACKAGING.iter().chain(parts) {
        zip.start_file(*name, SimpleFileOptions::default()).unwrap();
        zip.write_all(content).unwrap();
    }
    zip.finish().unwrap()
}

#[test]
fn round_trip_preserves_geometry_placement_and_vendor_parts() {
    let mesh = vec![b'v'; 128 * 1024];
    let vendor_parts: &[(&str, &[u8])] = &[
        (MODEL, b"<model><build>placement</build></model>"),
        (OBJECT, &mesh),
        ("Metadata/Über plate.png", &[0x89, 0x50, 0x4e, 0x47]),
        ("Metadata/project_settings.config", b"{\"plates\":2}"),
        ("Auxiliaries/credits.txt", b"creator and license"),
    ];
    let staged = stage(archive(vendor_parts), Limits::default()).unwrap();
    let serialized = serde_json::to_vec(staged.manifest()).unwrap();
    let manifest: Manifest = serde_json::from_slice(&serialized).unwrap();
    assert_eq!(&manifest, staged.manifest());

    let mesh_key = manifest
        .parts()
        .iter()
        .find(|part| part.path() == OBJECT)
        .unwrap()
        .digest();
    assert_eq!(mesh_key.to_string(), hex::encode(Sha256::digest(&mesh)));
    assert!(
        staged
            .open_blob(mesh_key)
            .unwrap()
            .metadata()
            .unwrap()
            .len()
            < 1024
    );

    let rebuilt = rebuild(&manifest, Cursor::new(Vec::new()), |id| {
        staged.open_blob(id)
    })
    .unwrap();
    let mut rebuilt = ZipArchive::new(rebuilt).unwrap();
    assert_eq!(rebuilt.len(), PACKAGING.len() + vendor_parts.len());
    for (name, expected) in PACKAGING.iter().chain(vendor_parts) {
        let mut contents = Vec::new();
        rebuilt
            .by_name(name)
            .unwrap()
            .read_to_end(&mut contents)
            .unwrap();
        assert_eq!(&contents, expected, "{name}");
    }
}

#[test]
fn reuse_is_keyed_by_content_regardless_of_part_path() {
    let before = stage(
        archive(&[
            (MODEL, b"before"),
            (OBJECT, b"same mesh"),
            ("Metadata/preview.png", b"preview"),
        ]),
        Limits::default(),
    )
    .unwrap();
    let after = stage(
        archive(&[
            (MODEL, b"after"),
            ("3D/Objects/renamed.model", b"same mesh"),
            ("Metadata/preview.png", b"preview"),
            ("Metadata/copied-preview.png", b"preview"),
        ]),
        Limits::default(),
    )
    .unwrap();

    let previous = before.manifest().blob_keys().collect::<Vec<_>>();
    let now = after.manifest().blob_keys().collect::<Vec<_>>();
    assert_eq!(now.len(), after.manifest().parts().len() - 1);
    let new = now
        .iter()
        .filter(|key| !previous.contains(key))
        .collect::<Vec<_>>();
    assert_eq!(new.len(), 1);
    assert_eq!(new[0].to_string(), hex::encode(Sha256::digest(b"after")));
}

#[test]
fn a_key_from_another_upload_does_not_open_a_staged_blob() {
    let first = stage(archive(&[(MODEL, b"one")]), Limits::default()).unwrap();
    let second = stage(archive(&[(MODEL, b"two")]), Limits::default()).unwrap();
    let missing = model_digest(second.manifest());
    assert_eq!(
        first.open_blob(missing).unwrap_err().kind(),
        std::io::ErrorKind::NotFound,
    );
}

#[test]
fn rejects_bad_paths_ambiguous_names_and_missing_model_parts() {
    for (parts, expected) in [
        (
            &[(MODEL, b"model".as_slice()), ("Metadata/../data", b"bytes")][..],
            "part path",
        ),
        (
            &[(MODEL, b"model".as_slice()), ("3D/3DMODEL.MODEL", b"other")][..],
            "duplicate",
        ),
        (
            &[("Metadata/data.txt", b"bytes".as_slice())][..],
            "required 3MF",
        ),
    ] {
        let error = stage(archive(parts), Limits::default())
            .err()
            .expect("archive refused");
        assert!(error.to_string().contains(expected), "{error}");
    }
}

#[test]
fn refuses_links_instead_of_turning_them_into_file_parts() {
    let input = archive(&[(MODEL, b"model")]);
    let mut with_link = ZipWriter::new_append(input).unwrap();
    with_link
        .add_symlink(
            "3D/object-link.model",
            "3dmodel.model",
            SimpleFileOptions::default(),
        )
        .unwrap();
    let parsed = stage(with_link.finish().unwrap(), Limits::default());
    assert!(matches!(
        parsed,
        Err(Error::Invalid("part is not a regular file"))
    ));
}

#[test]
fn bounds_the_archive_size_entry_count_and_expanded_bytes() {
    let parts = &[(MODEL, b"geometry".as_slice())];
    for limits in [
        Limits {
            archive_bytes: 10,
            ..Limits::default()
        },
        Limits {
            expanded_bytes: 10,
            ..Limits::default()
        },
        Limits {
            entries: 2,
            ..Limits::default()
        },
    ] {
        assert!(matches!(
            stage(archive(parts), limits),
            Err(Error::Limit(_))
        ));
    }
}

#[test]
fn a_valid_gzip_blob_from_the_wrong_key_is_not_silently_downloaded() {
    let staged = stage(archive(&[(MODEL, b"original")]), Limits::default()).unwrap();
    let model_key = model_digest(staged.manifest());
    for bytes in [b"modified".as_slice(), b"short", b"a longer substitution"] {
        let wrong = stage(archive(&[(MODEL, bytes)]), Limits::default()).unwrap();
        let wrong_key = model_digest(wrong.manifest());
        let result = rebuild(staged.manifest(), Cursor::new(Vec::new()), |key| {
            if key == model_key {
                wrong.open_blob(wrong_key)
            } else {
                staged.open_blob(key)
            }
        });
        assert!(matches!(result, Err(Error::Integrity(path)) if path == MODEL));
    }
}

fn model_digest(manifest: &Manifest) -> project_service::three_mf::BlobKey {
    manifest
        .parts()
        .iter()
        .find(|p| p.path() == MODEL)
        .unwrap()
        .digest()
}
