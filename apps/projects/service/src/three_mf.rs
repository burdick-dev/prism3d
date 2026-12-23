//! Lossless handling of 3MF package parts, independent of the object store.
//!
//! SHA-256 identifies the uncompressed bytes, so ZIP order and compression do not
//! affect blob reuse. Staging uses temporary files; only the manifest and immutable
//! gzip blobs need to be stored. We preserve part paths and payloads, not ZIP
//! container metadata, and don't interpret meshes or slicer settings.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fmt;
use std::fs::File;
use std::io::{self, BufReader, BufWriter, Read, Seek, Write};
use std::path::Path;

use flate2::{Compression, bufread::GzDecoder, write::GzEncoder};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tempfile::{NamedTempFile, TempDir, TempPath};
use zip::{
    CompressionMethod, ZipArchive, ZipWriter, result::ZipError, unstable::read::ZipIterable,
    write::SimpleFileOptions,
};

pub mod metadata;

const MIB: u64 = 1024 * 1024;
const MAX_PATH_BYTES: usize = 1024;

/// Bounds on the work of unpacking an archive, not on the original file.
#[derive(Clone, Copy)]
pub struct Limits {
    pub expanded_bytes: u64,
    pub entries: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            expanded_bytes: 512 * MIB,
            entries: 2048,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("3MF exceeds the {0} limit")]
    Limit(&'static str),
    #[error("invalid 3MF package: {0}")]
    Invalid(Defect),
    #[error("size or digest did not match for 3MF part {0:?}")]
    Integrity(String),
    #[error("could not read or write ZIP: {0}")]
    Zip(#[from] ZipError),
    #[error("could not read or write a 3MF part: {0}")]
    Io(#[from] io::Error),
}

/// What makes a package unusable as a 3MF.
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub enum Defect {
    #[error("duplicate part path")]
    DuplicatePath,
    #[error("overlapping ZIP entries")]
    OverlappingEntries,
    #[error("part is not a regular file")]
    NotRegularFile,
    #[error("unsafe or unsupported part path")]
    UnsafePath,
    #[error("missing required 3MF package parts")]
    MissingRequiredParts,
}

/// Object key suffix for a gzip blob; serialized as lowercase hex.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
pub struct BlobKey(#[serde(with = "hex::serde")] [u8; 32]);

impl BlobKey {
    pub(crate) fn bytes(self) -> [u8; 32] {
        self.0
    }
}

impl fmt::Display for BlobKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        for byte in self.0 {
            write!(formatter, "{byte:02x}")?;
        }
        Ok(())
    }
}

#[derive(Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Part {
    path: String,
    digest: BlobKey,
    size: u64,
}

impl Part {
    pub fn path(&self) -> &str {
        &self.path
    }

    pub fn digest(&self) -> BlobKey {
        self.digest
    }

    pub fn size(&self) -> u64 {
        self.size
    }
}

#[derive(Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Manifest {
    parts: Vec<Part>,
}

impl Manifest {
    pub fn parts(&self) -> &[Part] {
        &self.parts
    }

    pub fn blob_keys(&self) -> impl Iterator<Item = BlobKey> {
        self.parts
            .iter()
            .map(Part::digest)
            .collect::<BTreeSet<_>>()
            .into_iter()
    }
}

pub struct StagedPackage {
    blobs: BTreeMap<BlobKey, StagedBlob>,
    manifest: Manifest,
    _directory: TempDir,
}

struct StagedBlob(TempPath);

impl StagedBlob {
    fn open(&self) -> io::Result<File> {
        File::open(&self.0)
    }
}

impl StagedPackage {
    pub fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    /// Read a gzip blob for upload. The staging directory is removed on drop.
    pub fn open_blob(&self, key: BlobKey) -> io::Result<File> {
        self.blobs
            .get(&key)
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "3MF blob is not staged"))?
            .open()
    }

    /// Only the tempfile generator chooses local paths; keys identify S3 objects.
    pub(crate) fn blobs(&self) -> impl Iterator<Item = (BlobKey, &Path)> {
        self.blobs.iter().map(|(&key, file)| (key, file.0.as_ref()))
    }
}

pub fn stage<R: Read + Seek>(input: R, limits: Limits) -> Result<StagedPackage, Error> {
    let mut archive = check_archive(input, limits)?;
    let directory = tempfile::tempdir()?;
    let mut blobs = BTreeMap::new();
    let parts = stage_parts(&mut archive, &directory, &mut blobs, limits.expanded_bytes)?;
    check_paths(parts.iter().map(|part| part.path.as_str()))?;
    Ok(StagedPackage {
        blobs,
        manifest: Manifest { parts },
        _directory: directory,
    })
}

fn check_archive<R: Read + Seek>(mut input: R, limits: Limits) -> Result<ZipArchive<R>, Error> {
    // Bound the directory before ZipArchive allocates an index for it.
    if ZipIterable::try_new(&mut input, Default::default())?.len() > limits.entries {
        return Err(Error::Limit("entry count"));
    }
    let mut archive = ZipArchive::new(input)?;
    if archive.len() > limits.entries {
        return Err(Error::Limit("entry count"));
    }
    check_entry_layout(&mut archive)?;
    Ok(archive)
}

fn check_entry_layout<R: Read + Seek>(archive: &mut ZipArchive<R>) -> Result<(), Error> {
    if archive.has_duplicate_names() {
        return Err(Error::Invalid(Defect::DuplicatePath));
    }
    if archive.has_overlapping_entries()? {
        return Err(Error::Invalid(Defect::OverlappingEntries));
    }
    Ok(())
}

fn stage_parts<R: Read + Seek>(
    archive: &mut ZipArchive<R>,
    directory: &TempDir,
    blobs: &mut BTreeMap<BlobKey, StagedBlob>,
    mut remaining: u64,
) -> Result<Vec<Part>, Error> {
    let mut parts = Vec::new();
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index)?;
        if entry.is_dir() {
            continue;
        }
        if !entry.is_file() {
            return Err(Error::Invalid(Defect::NotRegularFile));
        }
        let size = entry.size();
        let path = entry.name()?.into_owned();
        check_path(&path)?;
        remaining = remaining
            .checked_sub(size)
            .ok_or(Error::Limit("expanded size"))?;
        let (digest, staged) = stage_blob(&mut entry, directory, &path, size)?;
        blobs.entry(digest).or_insert(staged);
        parts.push(Part { path, size, digest });
    }
    Ok(parts)
}

fn stage_blob(
    entry: &mut impl Read,
    directory: &TempDir,
    path: &str,
    size: u64,
) -> Result<(BlobKey, StagedBlob), Error> {
    let staged = NamedTempFile::new_in(directory.path())?;
    let mut compressed = GzEncoder::new(BufWriter::new(staged.as_file()), Compression::default());
    let digest = copy_and_hash(entry, &mut compressed, path, size)?;
    compressed.finish()?.flush()?;
    // Retain the generated path, but don't keep a descriptor open per part.
    Ok((digest, StagedBlob(staged.into_temp_path())))
}

/// Build a new ZIP by opening the gzip blob named by each part's hash. Check
/// the size and digest before finishing the archive. The caller should spool
/// the output and only serve it after this returns successfully.
pub fn rebuild<R: Read, W: Write + Seek>(
    manifest: &Manifest,
    output: W,
    mut open_blob: impl FnMut(BlobKey) -> io::Result<R>,
) -> Result<W, Error> {
    check_paths(manifest.parts.iter().map(|part| part.path.as_str()))?;
    let mut archive = ZipWriter::new(output);
    for part in &manifest.parts {
        let mut payload = GzDecoder::new(BufReader::new(open_blob(part.digest)?));
        let options = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Deflated)
            .large_file(part.size >= u64::from(u32::MAX));
        archive.start_file(&part.path, options)?;
        let digest = copy_and_hash(&mut payload, &mut archive, &part.path, part.size)?;
        if digest != part.digest {
            return Err(Error::Integrity(part.path.clone()));
        }
    }
    Ok(archive.finish()?)
}

pub(crate) fn copy_and_hash(
    source: &mut impl Read,
    destination: &mut impl Write,
    path: &str,
    mut remaining: u64,
) -> Result<BlobKey, Error> {
    let mut buffer = [0; 32 * 1024];
    let mut digest = Sha256::new();
    loop {
        let length = source.read(&mut buffer)?;
        if length == 0 {
            break;
        }
        remaining = remaining
            .checked_sub(length as u64)
            .ok_or_else(|| Error::Integrity(path.to_owned()))?;
        let chunk = &buffer[..length];
        digest.update(chunk);
        destination.write_all(chunk)?;
    }
    if remaining != 0 {
        return Err(Error::Integrity(path.to_owned()));
    }
    Ok(BlobKey(digest.finalize().into()))
}

fn check_path(path: &str) -> Result<(), Error> {
    if path.len() > MAX_PATH_BYTES
        || path.chars().any(forbidden_path_character)
        || path.split('/').any(forbidden_path_segment)
    {
        return Err(Error::Invalid(Defect::UnsafePath));
    }
    Ok(())
}

fn forbidden_path_character(character: char) -> bool {
    character.is_control() || matches!(character, '\\' | ':')
}

fn forbidden_path_segment(segment: &str) -> bool {
    matches!(segment, "" | "." | "..")
}

fn check_paths<'a>(paths: impl Iterator<Item = &'a str>) -> Result<(), Error> {
    let names = part_names(paths)?;
    let has_packaging = ["[content_types].xml", "_rels/.rels"]
        .iter()
        .all(|name| names.contains(*name));
    if !has_packaging || !names.iter().any(|path| is_model_part(path)) {
        return Err(Error::Invalid(Defect::MissingRequiredParts));
    }
    Ok(())
}

fn part_names<'a>(paths: impl Iterator<Item = &'a str>) -> Result<HashSet<String>, Error> {
    let mut names = HashSet::new();
    for path in paths {
        check_path(path)?;
        if !names.insert(path.to_ascii_lowercase()) {
            return Err(Error::Invalid(Defect::DuplicatePath));
        }
    }
    Ok(names)
}

fn is_model_part(path: &str) -> bool {
    path.starts_with("3d/") && path.ends_with(".model")
}
