//! A bundle is an untrusted list of original files, not a 3MF package.
//! Member paths identify the reviewed selection; never use them as disk paths.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, Read, Seek};

use unicode_normalization::UnicodeNormalization;
use zip::{ExtraField, ZipArchive, read::ZipFile, unstable::read::ZipIterable};

use super::{ApiError, files, worker::Reader};
use crate::three_mf::Limits;

#[cfg(test)]
mod tests;

const MAX_ENTRIES: usize = 128;
pub(super) const MAX_FILES: usize = 32;
const MAX_DEPTH: usize = 8;

/// Blocking. The caller holds the transfer lease and checks file kinds, the
/// reviewed selection and any additional 3MF expansion before publication.
pub(super) fn unpack(input: File, limits: Limits) -> Result<BTreeMap<String, File>, ApiError> {
    let mut archive = open_archive(Reader(input), limits)?;
    let mut paths = BTreeMap::new();
    let mut members = BTreeMap::new();
    let mut remaining = limits.expanded_bytes;
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).map_err(|_zip_error| invalid())?;
        check_type(&entry)?;
        let name = std::str::from_utf8(entry.name_raw()).map_err(|_utf8_error| invalid())?;
        register_path(&mut paths, name)?;
        if entry.is_dir() {
            if entry.size() != 0 || entry.read(&mut [0]).map_err(|_zip_error| invalid())? != 0 {
                return Err(invalid());
            }
            continue;
        }
        if members.len() == MAX_FILES {
            return Err(ApiError::size_limit());
        }
        remaining = remaining
            .checked_sub(entry.size())
            .ok_or(ApiError(
                axum::http::StatusCode::PAYLOAD_TOO_LARGE,
                "This ZIP expands beyond the unpacking limit. Add the files separately or split the bundle.",
            ))?;
        let name = name.to_owned();
        let file = spool(entry, &name)?;
        members.insert(name, file);
    }
    if members.is_empty() {
        return Err(ApiError::invalid(
            "Choose a ZIP containing at least one file.",
        ));
    }
    Ok(members)
}

fn invalid() -> ApiError {
    ApiError::invalid("Choose a valid ZIP with safe, distinct paths and regular files.")
}

fn open_archive(
    mut input: Reader<File>,
    limits: Limits,
) -> Result<ZipArchive<Reader<File>>, ApiError> {
    // ZipArchive builds an index before exposing len(), and coalesces equal
    // names. Read the raw count first, without allocating that index.
    let mut directory =
        ZipIterable::try_new(&mut input, Default::default()).map_err(|_zip_error| invalid())?;
    let count = directory.len();
    if count > MAX_ENTRIES.min(limits.entries) {
        return Err(ApiError::size_limit());
    }
    // Reject a broken directory rather than letting the indexer fall back to
    // an earlier, unchecked end record.
    for entry in directory.files().map_err(|_zip_error| invalid())? {
        entry.map_err(|_zip_error| invalid())?;
    }
    let mut archive = ZipArchive::new(input).map_err(|_zip_error| invalid())?;
    if archive.offset() != 0 || archive.len() != count {
        return Err(invalid());
    }
    // Covers duplicate names, overlapping ranges, missing entries, and
    // inconsistent paths, flags or sizes between local and central headers.
    archive
        .validate_header_consistency()
        .map_err(|_zip_error| invalid())?;
    Ok(archive)
}

fn check_type(entry: &ZipFile<'_, Reader<File>>) -> Result<(), ApiError> {
    // is_file() only excludes directories and symlinks. Check the Unix type
    // bits even if the writer identified itself as DOS. Zero means unspecified.
    let attributes = entry.external_attributes();
    let kind = (attributes >> 16) & 0o170000;
    let expected = if entry.is_dir() { 0o040000 } else { 0o100000 };
    const DOS_DIRECTORY: u32 = 0x10;
    const VOLUME_DEVICE_OR_REPARSE: u32 = 0x08 | 0x40 | 0x400;
    let unix_mismatch = kind != 0 && kind != expected;
    let dos_mismatch = attributes & DOS_DIRECTORY != 0 && !entry.is_dir();
    if unix_mismatch || dos_mismatch || attributes & VOLUME_DEVICE_OR_REPARSE != 0 {
        return Err(invalid());
    }
    if entry.extra_data_fields().any(ambiguous_field) {
        return Err(invalid());
    }
    Ok(())
}

fn ambiguous_field(field: &ExtraField) -> bool {
    match field {
        // The decoder can substitute an alternate name before name_raw().
        ExtraField::UnicodePath(_) => true,
        // PKWARE Unix and ASi Unix can supply link targets or device metadata.
        ExtraField::Custom(field) => matches!(field.header_id, 0x000d | 0x756e),
        _ => false,
    }
}

fn register_path(paths: &mut BTreeMap<String, String>, path: &str) -> Result<(), ApiError> {
    if path.is_empty() {
        return Err(invalid());
    }
    let mut key = String::new();
    let mut exact = String::new();
    for (depth, part) in path.split_inclusive('/').enumerate() {
        if depth >= MAX_DEPTH {
            return Err(invalid());
        }
        let segment = part.strip_suffix('/').unwrap_or(part);
        let normalized = normalize(segment)?;
        if !part.ends_with('/') && normalized.ends_with(".ZIP") {
            return Err(ApiError::invalid("Nested ZIP bundles are not supported."));
        }
        // Register implicit parents too. The exact prefix includes the slash
        // for a directory, while the lookup key deliberately does not.
        exact.push_str(part);
        key.push_str(&normalized);
        if let Some(previous) = paths.insert(key.clone(), exact.clone())
            && previous != exact
        {
            return Err(invalid());
        }
        key.push('/');
    }
    Ok(())
}

fn normalize(segment: &str) -> Result<String, ApiError> {
    files::file_name(segment)?;
    // Comparison only. Revalidate after compatibility composition, which can
    // introduce separators, periods and whitespace not in the original.
    let key: String = segment
        .nfkc()
        .flat_map(char::to_lowercase)
        .flat_map(char::to_uppercase)
        .nfkc()
        .collect();
    files::file_name(&key)?;
    if key.chars().any(ambiguous_character) {
        return Err(invalid());
    }
    let stem = key.split('.').next().unwrap_or_default().trim_end();
    if matches!(stem, "CON" | "PRN" | "AUX" | "NUL")
        || matches!(
            stem.as_bytes(),
            [b'C', b'O', b'M', b'0'..=b'9'] | [b'L', b'P', b'T', b'0'..=b'9']
        )
    {
        return Err(invalid());
    }
    Ok(key)
}

fn ambiguous_character(c: char) -> bool {
    matches!(
        c,
        '<' | '>' | '"' | '|' | '?' | '*'
            | '∕' | '⁄' | '∖'
            | '\u{200b}'..='\u{200f}'
            | '\u{2028}'..='\u{202e}'
            | '\u{2066}'..='\u{2069}'
            | '\u{feff}' | '\u{fffd}'
    )
}

fn spool(entry: ZipFile<'_, Reader<File>>, name: &str) -> Result<File, ApiError> {
    let mut output = tempfile::tempfile().map_err(ApiError::local_cause("create ZIP member"))?;
    let size = entry.size();
    // Read through EOF for the ZIP decoder's CRC check, but never inflate a
    // dishonest member beyond the reserved size plus one probe byte.
    let mut reader = Reader(entry).take(size.saturating_add(1));
    let copied = io::copy(&mut reader, &mut output).map_err(|error| match error.kind() {
        io::ErrorKind::InvalidData | io::ErrorKind::UnexpectedEof => invalid(),
        _ => ApiError::local("spool ZIP member"),
    })?;
    if copied != size {
        return Err(invalid());
    }
    // These formats are ZIP containers themselves. They remain originals,
    // never a second list of files to import. Check the footer rather than
    // assuming a disguised ZIP will start with a local header at byte zero.
    if !matches!(files::extension(name).as_str(), "3mf" | "fcstd" | "f3d")
        && ZipIterable::try_new(&mut output, Default::default()).is_ok()
    {
        return Err(ApiError::invalid("Nested ZIP bundles are not supported."));
    }
    output
        .rewind()
        .map_err(ApiError::local_cause("rewind ZIP member"))?;
    Ok(output)
}
