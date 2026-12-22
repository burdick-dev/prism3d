//! Read only the verified parts needed for a single-document 3MF preview.

mod geometry;
mod model;
#[cfg(test)]
mod tests;
mod xml;

use axum::extract::rejection::PathRejection;
use axum::extract::{Path, State};
use axum::http::header;
use axum::response::{IntoResponse, Response};
use flate2::bufread::GzDecoder;
use uuid::Uuid;

use super::{ApiError, Library, STORAGE_TIMEOUT, settings, storage, store, with_codec};
use crate::Profile;
use crate::three_mf::{self, BlobKey, Manifest, Part, metadata::RELATIONSHIPS_PATH};

const MODEL_LIMIT: u64 = 12 * 1024 * 1024;
const LINKS_LIMIT: u64 = 64 * 1024;

fn unsupported() -> ApiError {
    ApiError::invalid("This revision has no supported 3MF mesh preview.")
}

pub(super) async fn preview(
    State(state): State<Library>,
    profile: Profile,
    path: Result<Path<(Uuid, Uuid)>, PathRejection>,
) -> Result<Response, ApiError> {
    let Path((project, revision)) = path.map_err(|_rejection| ApiError::not_found())?;
    let lease = state.begin_transfer()?;
    let saved = store::revision(&state.pool, profile.0, project, revision)
        .await?
        .ok_or_else(ApiError::not_found)?;
    let manifest = saved.manifest.ok_or_else(unsupported)?;
    store::verify_manifest(Some(&manifest), saved.manifest_sha256.as_deref())?;
    let (links, model) = parts(&manifest)?;
    let backend = settings::reader(&state, saved.location_id).await?;
    let path = model.path().to_owned();
    let (links, model) = tokio::time::timeout(STORAGE_TIMEOUT, async {
        let links = StoredPart::read(&backend, links).await?;
        let model = StoredPart::read(&backend, model).await?;
        Ok::<_, ApiError>((links, model))
    })
    .await
    .map_err(|_elapsed| ApiError::storage("time out reading mesh"))??;
    let bytes = with_codec(lease, move || {
        xml::check_links(&links.decode()?, &path).map_err(|_invalid| unsupported())?;
        model::preview(&model.decode()?).map_err(|_invalid| unsupported())
    })
    .await?;
    Ok((
        [
            (header::CONTENT_TYPE, "application/octet-stream"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        bytes,
    )
        .into_response())
}

fn parts(manifest: &Manifest) -> Result<(&Part, &Part), ApiError> {
    let single = |extension: &str| {
        let mut matches = manifest.parts().iter().filter(|part| {
            part.path()
                .rsplit_once('.')
                .is_some_and(|(_, ext)| ext.eq_ignore_ascii_case(extension))
        });
        let first = matches.next().ok_or_else(unsupported)?;
        matches
            .next()
            .is_none()
            .then_some(first)
            .ok_or_else(unsupported)
    };
    let links = single("rels")?;
    let model = single("model")?;
    if !links.path().eq_ignore_ascii_case(RELATIONSHIPS_PATH)
        || !(1..=LINKS_LIMIT).contains(&links.size())
        || !(1..=MODEL_LIMIT).contains(&model.size())
    {
        return Err(unsupported());
    }
    Ok((links, model))
}

struct StoredPart {
    key: BlobKey,
    size: u64,
    compressed: Vec<u8>,
}

impl StoredPart {
    async fn read(backend: &storage::Backend, part: &Part) -> Result<Self, ApiError> {
        let key = part.digest();
        let size = part.size();
        let compressed = backend
            .read_small_part(key, storage::compressed_limit(size, 1))
            .await?
            .ok_or_else(|| ApiError::storage("check compressed mesh part size"))?;
        Ok(Self {
            key,
            size,
            compressed,
        })
    }

    fn decode(self) -> Result<String, ApiError> {
        let mut gzip = GzDecoder::new(self.compressed.as_slice());
        // Only a capacity hint: the copy below enforces the size.
        let mut bytes = Vec::with_capacity(usize::try_from(self.size).unwrap_or_default());
        let digest = three_mf::copy_and_hash(&mut gzip, &mut bytes, "mesh", self.size)
            .map_err(ApiError::storage_cause("decode mesh part"))?;
        if digest != self.key || !gzip.into_inner().is_empty() {
            return Err(ApiError::storage("verify mesh part"));
        }
        String::from_utf8(bytes).map_err(|_utf8_error| unsupported())
    }
}
