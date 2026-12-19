//! Best-effort display metadata from local 3MF package parts.

use std::{
    collections::BTreeSet,
    io::{self, BufReader, Read},
};

use flate2::read::GzDecoder;

use super::{BlobKey, MIB, Manifest, Part, copy_and_hash};

mod cover;
mod description;
mod model;
mod relationships;

pub const RELATIONSHIPS_PATH: &str = "_rels/.rels";
const ROOT_MODEL: &str = "3D/3dmodel.model";
const MODEL_SETTINGS: &str = "Metadata/model_settings.config";
const RELATIONSHIPS_LIMIT: u64 = 64 * 1024;
const SETTINGS_LIMIT: u64 = 512 * 1024;
const PLATE_JSON_LIMIT: u64 = 64 * 1024;
/// Maximum uncompressed prefix examined for a root model's metadata.
pub const MODEL_PREFIX_LIMIT: u64 = 256 * 1024;
/// Allow room for the gzip framing and incompressible data in that prefix.
pub const COMPRESSED_MODEL_PREFIX_LIMIT: u64 = MODEL_PREFIX_LIMIT + GZIP_OVERHEAD;
/// Maximum uncompressed byte size of a cover image.
pub const COVER_LIMIT: u64 = 4 * MIB;
const GZIP_OVERHEAD: u64 = 64 * 1024;

/// Missing, unreadable, or unsupported optional fields are `None`.
#[derive(Debug, Default, Eq, PartialEq)]
pub struct Metadata {
    pub title: Option<String>,
    pub creator: Option<String>,
    pub license: Option<String>,
    /// Plain text, not HTML. Render as text with newlines preserved.
    pub description: Option<String>,
    pub profile_title: Option<String>,
    pub profile_author: Option<String>,
    pub plate_count: Option<u32>,
    pub cover: Option<Cover>,
}

/// One validated embedded raster, identified by its exact manifest path.
#[derive(Debug, Eq, PartialEq)]
pub struct Cover {
    pub path: String,
    pub content_type: &'static str,
}

/// Extract display metadata from staged or stored gzip blobs. Does no networking
/// or writes. Only a bounded prefix of the root model is read; geometry is not parsed.
pub fn read<R: Read>(
    manifest: &Manifest,
    mut open: impl FnMut(BlobKey) -> io::Result<R>,
) -> Metadata {
    let parts = Candidates::find(manifest, &mut open);
    let mut metadata = parts
        .models
        .iter()
        .find_map(|part| {
            let gzip = open(part.digest())
                .ok()?
                .take(COMPRESSED_MODEL_PREFIX_LIMIT);
            model::read(BufReader::new(
                GzDecoder::new(gzip).take(MODEL_PREFIX_LIMIT),
            ))
        })
        .unwrap_or_default();
    metadata.cover = parts.covers.iter().find_map(|part| {
        let bytes = read_part(part, COVER_LIMIT, &mut open)?;
        let content_type = cover::content_type(part.path(), &bytes)?;
        Some(Cover {
            path: part.path().to_owned(),
            content_type,
        })
    });
    metadata.plate_count = plate_count(&parts, &mut open);
    metadata
}

/// List the parts `read` might open, in priority order. The callback is only
/// called for `_rels/.rels` (64 KiB uncompressed limit), if present and eligible.
/// The result includes that relationships part, followed by root model and cover
/// candidates, Bambu settings (512 KiB), and plate JSONs (64 KiB per part).
pub fn candidate_parts<R: Read>(
    manifest: &Manifest,
    mut open_relationships: impl FnMut(BlobKey) -> io::Result<R>,
) -> Vec<&Part> {
    let parts = Candidates::find(manifest, &mut open_relationships);
    parts
        .relationships
        .into_iter()
        .chain(parts.models)
        .chain(parts.covers)
        .chain(parts.settings)
        .chain(parts.plate_json)
        .collect()
}

struct Candidates<'a> {
    relationships: Option<&'a Part>,
    models: Vec<&'a Part>,
    covers: Vec<&'a Part>,
    settings: Option<&'a Part>,
    plate_json: Vec<&'a Part>,
}

impl<'a> Candidates<'a> {
    fn find<R: Read>(
        manifest: &'a Manifest,
        open: &mut impl FnMut(BlobKey) -> io::Result<R>,
    ) -> Self {
        let relationships = find_part(manifest, RELATIONSHIPS_PATH)
            .filter(|part| eligible(part, RELATIONSHIPS_LIMIT));
        let links = relationships
            .and_then(|part| read_part(part, RELATIONSHIPS_LIMIT, open))
            .and_then(|bytes| relationships::read(&bytes, manifest))
            .unwrap_or_default();

        let mut models = Vec::new();
        if let Some(part) = links.model {
            models.push(part);
        }
        if let Some(part) = find_part(manifest, ROOT_MODEL) {
            push_new(&mut models, part);
        }
        Self {
            relationships,
            models,
            covers: cover::candidates(manifest, links.thumbnails),
            settings: find_part(manifest, MODEL_SETTINGS)
                .filter(|part| eligible(part, SETTINGS_LIMIT)),
            plate_json: manifest
                .parts()
                .iter()
                .filter(|part| {
                    eligible(part, PLATE_JSON_LIMIT) && plate_json_id(part.path()).is_some()
                })
                .collect(),
        }
    }
}

fn find_part<'a>(manifest: &'a Manifest, path: &str) -> Option<&'a Part> {
    manifest
        .parts()
        .iter()
        .find(|part| part.path().eq_ignore_ascii_case(path))
}

fn push_new<'a>(parts: &mut Vec<&'a Part>, part: &'a Part) {
    if !parts.contains(&part) {
        parts.push(part);
    }
}

fn eligible(part: &Part, limit: u64) -> bool {
    (1..=limit).contains(&part.size)
}

fn read_part<R: Read>(
    part: &Part,
    limit: u64,
    open: &mut impl FnMut(BlobKey) -> io::Result<R>,
) -> Option<Vec<u8>> {
    if !eligible(part, limit) {
        return None;
    }
    let gzip = open(part.digest()).ok()?.take(part.size + GZIP_OVERHEAD);
    let mut payload = GzDecoder::new(gzip);
    let mut bytes = Vec::new();
    let digest = copy_and_hash(&mut payload, &mut bytes, part.path(), part.size).ok()?;
    (digest == part.digest()).then_some(bytes)
}

fn plate_count<R: Read>(
    parts: &Candidates<'_>,
    open: &mut impl FnMut(BlobKey) -> io::Result<R>,
) -> Option<u32> {
    parts
        .settings
        .and_then(|part| read_part(part, SETTINGS_LIMIT, open))
        .and_then(|bytes| count_plate_settings(&bytes))
        .or_else(|| count_plate_json(&parts.plate_json, open))
}

fn count_plate_settings(bytes: &[u8]) -> Option<u32> {
    let document = roxmltree::Document::parse(std::str::from_utf8(bytes).ok()?).ok()?;
    let config = document.root_element();
    if !config.has_tag_name("config") {
        return None;
    }
    let plates = config.children().filter(|node| node.has_tag_name("plate"));
    let ids: BTreeSet<_> = plates
        .filter_map(|plate| {
            plate
                .children()
                .find(|node| {
                    node.has_tag_name("metadata") && node.attribute("key") == Some("plater_id")
                })?
                .attribute("value")?
                .parse::<u32>()
                .ok()
                .filter(|&id| id > 0)
        })
        .collect();
    nonempty_count(ids.len())
}

fn count_plate_json<R: Read>(
    parts: &[&Part],
    open: &mut impl FnMut(BlobKey) -> io::Result<R>,
) -> Option<u32> {
    #[derive(serde::Deserialize)]
    struct Plate {
        #[serde(rename = "bbox_objects")]
        _objects: Vec<serde::de::IgnoredAny>,
    }
    let ids: BTreeSet<_> = parts
        .iter()
        .filter_map(|part| {
            let id = plate_json_id(part.path())?;
            let bytes = read_part(part, PLATE_JSON_LIMIT, open)?;
            serde_json::from_slice::<Plate>(&bytes).ok()?;
            Some(id)
        })
        .collect();
    nonempty_count(ids.len())
}

fn plate_json_id(path: &str) -> Option<u32> {
    let normalized = path.to_ascii_lowercase();
    let digits = normalized
        .strip_prefix("metadata/plate_")?
        .strip_suffix(".json")?;
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    digits.parse::<u32>().ok().filter(|&id| id > 0)
}

fn nonempty_count(count: usize) -> Option<u32> {
    u32::try_from(count).ok().filter(|&count| count > 0)
}
