use std::collections::BTreeMap;
use std::fs::File;
use std::io::{Cursor, Read, Seek, Write};

use axum::http::StatusCode;
use zip::{
    CompressionMethod, ZipWriter,
    write::{FullFileOptions, SimpleFileOptions},
};

use super::unpack;
use crate::three_mf::Limits;

fn archive(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    for &(name, content) in entries {
        if name.ends_with('/') {
            zip.add_directory(name, options).unwrap();
        } else {
            zip.start_file(name, options).unwrap();
            zip.write_all(content).unwrap();
        }
    }
    zip.finish().unwrap().into_inner()
}

fn open(bytes: &[u8], limits: Limits) -> Result<BTreeMap<String, File>, StatusCode> {
    let mut input = tempfile::tempfile().unwrap();
    input.write_all(bytes).unwrap();
    unpack(input, limits).map_err(|error| error.0)
}

fn invalid(bytes: &[u8]) {
    assert_eq!(
        open(bytes, Limits::default()).unwrap_err(),
        StatusCode::UNPROCESSABLE_ENTITY
    );
}

#[test]
fn exact_member_paths_and_bytes_survive_without_extracting_directories() {
    let package = archive(&[("part.xml", b"package")]);
    let bytes = archive(&[
        ("Source/Cafe\u{301}.FCStd", &package),
        ("Source/", b""),
        ("Plates/print.3mf", &package),
        ("a/b/c/d/e/f/g/part.stl", b"\0\xffmesh"),
        ("other/part.stl", b"other"),
    ]);
    let mut files = open(&bytes, Limits::default()).unwrap();
    assert_eq!(files.len(), 4);
    for (path, expected) in [
        ("Source/Cafe\u{301}.FCStd", package.as_slice()),
        ("Plates/print.3mf", &package),
        ("a/b/c/d/e/f/g/part.stl", b"\0\xffmesh"),
        ("other/part.stl", b"other"),
    ] {
        let file = files.get_mut(path).unwrap();
        assert_eq!(file.stream_position().unwrap(), 0);
        let mut actual = Vec::new();
        file.read_to_end(&mut actual).unwrap();
        assert_eq!(actual, expected);
        file.rewind().unwrap();
    }
}

#[test]
fn an_unsafe_final_path_invalidates_the_whole_bundle_including_directories() {
    for name in [
        "/part.stl",
        "C:/part.stl",
        "a\\part.stl",
        "a//part.stl",
        "./part.stl",
        "a/../part.stl",
        "../",
        "a/./",
        "a/\0.stl",
        "one\nline.step",
        "file.stl ",
        " part.stl",
        "name./file.stl",
        "name:stream.stl",
        "NUL.stl",
        "COM9.stl",
        "LPT1.stl",
        "x\u{202e}lts.stl",
        "drawing\u{2066}.step",
        "a∕b.stl",
        "a／b.stl",
        "．．/file.stl",
        "a/b/c/d/e/f/g/h/i.stl",
    ] {
        let bytes = archive(&[("valid.stl", b"mesh"), (name, b"data")]);
        assert!(open(&bytes, Limits::default()).is_err(), "{name:?}");
    }
}

#[test]
fn normalized_collisions_and_file_directory_conflicts_are_order_independent() {
    for (left, right) in [
        ("Case.stl", "case.STL"),
        ("É.stp", "e\u{301}.stp"),
        ("Ｇ.stl", "G.stl"),
        ("Models/a.stl", "models/b.stl"),
        ("model.stl", "model.stl/"),
        ("part.stl", "PART.stl/other.obj"),
        ("a/", "A/"),
    ] {
        for (first, second) in [(left, right), (right, left)] {
            let bytes = archive(&[("ok.stp", b"ok"), (first, b"a"), (second, b"b")]);
            invalid(&bytes);
        }
    }
}

#[test]
fn rejects_duplicate_raw_names_non_utf8_and_conflicting_local_names() {
    let bytes = archive(&[("one.stl", b"first"), ("two.stl", b"second")]);
    let offsets: Vec<_> = bytes
        .windows(7)
        .enumerate()
        .filter_map(|(i, name)| (name == b"two.stl").then_some(i))
        .collect();
    assert_eq!(offsets.len(), 2);
    for replacement in [b"one.stl", b"\xffwo.stl"] {
        let mut renamed = bytes.clone();
        for &offset in &offsets {
            renamed[offset..offset + 7].copy_from_slice(replacement);
        }
        invalid(&renamed);
    }
    let mut mismatch = bytes;
    mismatch[offsets[0]] = b'x';
    invalid(&mismatch);
}

fn central_header(bytes: &[u8]) -> usize {
    bytes
        .windows(4)
        .position(|sig| sig == b"PK\x01\x02")
        .unwrap()
}

#[test]
fn an_unrecognized_vendor_field_does_not_discard_the_original_member() {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let mut options = FullFileOptions::default();
    options
        .add_extra_field(0xf00d, b"vendor metadata", false)
        .unwrap();
    zip.start_file("plain.stl", options).unwrap();
    zip.write_all(b"mesh").unwrap();
    let bytes = zip.finish().unwrap().into_inner();
    let mut members = open(&bytes, Limits::default()).unwrap();
    let mut original = Vec::new();
    members
        .remove("plain.stl")
        .unwrap()
        .read_to_end(&mut original)
        .unwrap();
    assert_eq!(original, b"mesh");
    assert!(members.is_empty());
}

#[test]
fn rejects_links_special_files_and_contradictory_file_types() {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    zip.start_file("target.stl", SimpleFileOptions::default())
        .unwrap();
    zip.write_all(b"mesh").unwrap();
    zip.add_symlink("link.stl", "target.stl", SimpleFileOptions::default())
        .unwrap();
    invalid(&zip.finish().unwrap().into_inner());

    // Unix FIFO, device, socket, directory without a slash, DOS reparse point.
    for attributes in [
        0o010000_u32 << 16,
        0o020000 << 16,
        0o140000 << 16,
        0o040000 << 16,
        0x400,
    ] {
        let mut bytes = archive(&[("part.stl", b"data"), ("ok.stl", b"mesh")]);
        let offset = central_header(&bytes) + 38;
        bytes[offset..offset + 4].copy_from_slice(&attributes.to_le_bytes());
        invalid(&bytes);
    }
}

#[test]
fn directories_cannot_hide_payloads_or_bad_checksums() {
    let mut bytes = archive(&[("fold/", b""), ("one.stl", b"first")]);
    let central = central_header(&bytes);
    // A directory must be read through EOF as well.
    for start in [14, central + 16] {
        bytes[start..start + 4].copy_from_slice(&1_u32.to_le_bytes());
    }
    invalid(&bytes);

    let mut bytes = archive(&[("foldX", b"hidden"), ("one.stl", b"first")]);
    let central = central_header(&bytes);
    bytes[30 + 4] = b'/';
    bytes[central + 46 + 4] = b'/';
    bytes[central + 38..central + 42].copy_from_slice(&(0o040000_u32 << 16).to_le_bytes());
    invalid(&bytes);
}

#[test]
fn refuses_nested_bundles_even_if_renamed_or_prefixed() {
    invalid(&archive(&[("nested.ZiP", b"not even a zip")]));
    let nested = archive(&[("part.stl", b"mesh")]);
    invalid(&archive(&[("disguised.stl", &nested)]));
    let prefixed = [b"prefix".as_slice(), &nested].concat();
    invalid(&archive(&[("prefixed.obj", &prefixed)]));
}

#[test]
fn requires_one_to_32_files_and_counts_directories_toward_128_entries() {
    invalid(&archive(&[("empty/", b"")]));
    let names: Vec<_> = (0..96)
        .map(|n| format!("dir{n}/"))
        .chain((0..33).map(|n| format!("{n}.step")))
        .collect();
    let entries: Vec<_> = names
        .iter()
        .map(|name| (name.as_str(), b"file".as_slice()))
        .collect();
    let allowed = archive(&entries[..128]);
    assert_eq!(open(&allowed, Limits::default()).unwrap().len(), 32);
    let mut too_many_entries = entries[..128].to_vec();
    too_many_entries.push(("extra/", b""));
    for too_many in [&too_many_entries[..], &entries[96..]] {
        assert_eq!(
            open(&archive(too_many), Limits::default()).unwrap_err(),
            StatusCode::PAYLOAD_TOO_LARGE
        );
    }
}

#[test]
fn the_expansion_budget_applies_to_all_members_together() {
    let content = [0; 4096];
    let bytes = archive(&[("one.stl", &content), ("two.stl", &content)]);
    assert!(bytes.len() < 4096);
    let limits = Limits {
        expanded_bytes: 8192,
        ..Limits::default()
    };
    assert_eq!(open(&bytes, limits).unwrap().len(), 2);
    assert_eq!(
        open(
            &bytes,
            Limits {
                expanded_bytes: 8191,
                ..limits
            }
        )
        .unwrap_err(),
        StatusCode::PAYLOAD_TOO_LARGE
    );
}

#[test]
fn matching_headers_do_not_excuse_a_bad_crc_or_false_expanded_size() {
    let bytes = archive(&[("part.stl", &[0; 4096])]);
    let central = central_header(&bytes);
    // Patch both headers so structural validation alone cannot catch corruption.
    for (local, directory, value) in [(14, 16, 0_u32), (22, 24, 1), (22, 24, 4097)] {
        let mut corrupt = bytes.clone();
        for start in [local, central + directory] {
            corrupt[start..start + 4].copy_from_slice(&value.to_le_bytes());
        }
        invalid(&corrupt);
    }
}
