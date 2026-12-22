mod legacy;

use std::io::Read;
use std::time::Duration;

use axum::extract::rejection::PathRejection;
use axum::extract::{Path, State};
use axum::http::{HeaderValue, header};
use axum::response::{IntoResponse, Response};
use flate2::bufread::GzDecoder;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::{ApiError, Library, settings, store, with_codec};
use crate::Profile;
use crate::three_mf::{BlobKey, Manifest, StagedPackage, metadata};

const MAX_COVER: u64 = metadata::COVER_LIMIT;
const COVER_TIMEOUT: Duration = Duration::from_secs(8);

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Discovery {
    pub(super) title: Option<String>,
    pub(super) snippet: Option<String>,
    pub(super) thumbnail_url: Option<String>,
}

#[derive(Clone, Deserialize, Serialize)]
pub(super) struct Embedded {
    pub(super) title: Option<String>,
    pub(super) creator: Option<String>,
    pub(super) license: Option<String>,
    #[serde(default)]
    pub(super) profile_author: Option<String>,
    #[serde(default)]
    pub(super) legacy: bool,
    description: Option<String>,
    pub(super) profile_title: Option<String>,
    plate_count: Option<u32>,
    file_size: Option<u64>,
    cover: Option<Cover>,
}

#[derive(Serialize)]
pub(super) struct Details {
    description: Option<String>,
    profile_title: Option<String>,
    plate_count: Option<u32>,
    file_size: Option<u64>,
    has_cover: bool,
}

impl Embedded {
    pub(super) fn from_staged(staged: &StagedPackage, file_size: Option<u64>) -> Self {
        let manifest = staged.manifest();
        let metadata = metadata::read(manifest, |key| staged.open_blob(key));
        Self::from_metadata(manifest, metadata, file_size)
    }

    fn from_metadata(
        manifest: &Manifest,
        metadata: metadata::Metadata,
        file_size: Option<u64>,
    ) -> Self {
        let cover = metadata
            .cover
            .and_then(|cover| Cover::from_part(manifest, cover));
        Self {
            title: metadata.title,
            creator: metadata.creator,
            license: metadata.license,
            profile_author: metadata.profile_author,
            legacy: false,
            description: metadata.description,
            profile_title: metadata.profile_title,
            plate_count: metadata.plate_count,
            file_size,
            cover,
        }
    }

    pub(super) fn details(&self) -> Details {
        Details {
            description: self.description.as_deref().and_then(display_description),
            profile_title: self.profile_title.clone(),
            plate_count: self.plate_count,
            file_size: self.file_size,
            has_cover: self.cover.is_some(),
        }
    }
}

fn display_description(description: &str) -> Option<String> {
    // Older projections left escaped nonbreaking spaces in plain text. Do not
    // parse saved text as markup or change the imported revision.
    if !description.contains("&nbsp;") {
        return Some(description.to_owned());
    }
    let spacing = description.replace("&nbsp;", " ");
    let paragraphs: Vec<_> = spacing
        .split("\n\n")
        .map(str::trim)
        .filter(|paragraph| !paragraph.is_empty())
        .collect();
    (!paragraphs.is_empty()).then(|| paragraphs.join("\n\n"))
}

pub(super) fn filename_title(name: &str) -> String {
    name.rsplit_once('.')
        .map_or(name, |(stem, _)| stem)
        .trim()
        .to_owned()
}

#[derive(Clone, Copy, Deserialize, Serialize)]
enum Media {
    Png,
    Jpeg,
    Webp,
}

impl Media {
    fn header(self) -> HeaderValue {
        HeaderValue::from_static(match self {
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
            Self::Webp => "image/webp",
        })
    }
}

#[derive(Clone, Copy, Deserialize, Serialize)]
struct Cover {
    digest: BlobKey,
    size: u64,
    media: Media,
}

impl Cover {
    fn from_part(manifest: &Manifest, input: metadata::Cover) -> Option<Self> {
        let media = match input.content_type {
            "image/png" => Media::Png,
            "image/jpeg" => Media::Jpeg,
            "image/webp" => Media::Webp,
            _ => return None,
        };
        let part = manifest
            .parts()
            .iter()
            .find(|part| part.path() == input.path && part.size() <= MAX_COVER)?;
        Some(Self {
            digest: part.digest(),
            size: part.size(),
            media,
        })
    }

    fn decode(self, bytes: Vec<u8>) -> Result<Vec<u8>, ApiError> {
        let mut image = Vec::new();
        GzDecoder::new(bytes.as_slice())
            .take(self.size + 1)
            .read_to_end(&mut image)
            .map_err(ApiError::storage_cause("decode project cover"))?;
        if image.len() as u64 != self.size
            || <[u8; 32]>::from(Sha256::digest(&image)) != self.digest.bytes()
        {
            return Err(ApiError::storage("verify project cover"));
        }
        Ok(image)
    }
}

pub(super) async fn cover(
    State(state): State<Library>,
    profile: Profile,
    path: Result<Path<Uuid>, PathRejection>,
) -> Result<Response, ApiError> {
    let Path(id) = path.map_err(|_rejection| ApiError::not_found())?;
    let project = store::get(&state.pool, profile.0, id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    let cover = project
        .embedded
        .and_then(|embedded| embedded.cover)
        .filter(|cover| cover.size <= MAX_COVER)
        .ok_or_else(ApiError::not_found)?;
    let permit = tokio::time::timeout(COVER_TIMEOUT, state.cover_slots.clone().acquire_owned())
        .await
        .map_err(|_elapsed| ApiError::storage("wait for project cover slot"))?
        .map_err(|_closed| ApiError::internal("acquire project cover slot"))?;
    let bucket = settings::reader(&state, project.location_id).await?;
    let bytes = tokio::time::timeout(
        COVER_TIMEOUT,
        bucket.read_small_part(cover.digest, MAX_COVER + MAX_COVER / 8),
    )
    .await
    .map_err(|_elapsed| ApiError::storage("time out reading project cover"))??
    .ok_or_else(|| ApiError::storage("check compressed cover size"))?;
    let image = with_codec(std::sync::Arc::new(permit), move || cover.decode(bytes)).await?;
    Ok((
        [
            (header::CONTENT_TYPE, cover.media.header()),
            (
                header::X_CONTENT_TYPE_OPTIONS,
                HeaderValue::from_static("nosniff"),
            ),
        ],
        image,
    )
        .into_response())
}

pub(super) use legacy::{Backfills, hydrate};
