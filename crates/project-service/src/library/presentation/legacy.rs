use std::collections::{BTreeMap, btree_map::Entry};
use std::io::{self, Cursor};
use std::sync::Arc;
use std::time::Duration;

use sqlx::types::Json;
use uuid::Uuid;

use super::Embedded;
use crate::library::{ApiError, Lease, Library, settings, storage::Bucket, store, with_codec};
use crate::three_mf::{BlobKey, Manifest, metadata};

const BACKFILL_TIMEOUT: Duration = Duration::from_secs(4);
const MAX_PREFETCH: u64 = 12 * 1024 * 1024;
const MAX_PART: u64 = 4 * 1024 * 1024 + 512 * 1024;
const MAX_RELATIONSHIPS: u64 = 72 * 1024;

/// Older revisions have no display projection. Opening one can add it without
/// altering the revision or downloading the complete archive.
pub(crate) async fn hydrate(
    state: &Library,
    profile: Uuid,
    mut project: store::Project,
) -> store::Project {
    if project.embedded.is_some() {
        return project.with_presentation();
    }
    if let Ok(Ok(embedded)) = tokio::time::timeout(
        BACKFILL_TIMEOUT,
        read_saved_details(state, profile, project.id, project.revision_id),
    )
    .await
    {
        project.embedded = Some(Json(embedded));
        return project.with_presentation();
    }
    project
}

async fn read_saved_details(
    state: &Library,
    profile: Uuid,
    project: Uuid,
    revision: Uuid,
) -> Result<Embedded, ApiError> {
    let lease = state.begin_transfer()?;
    let revision_row = store::revision(&state.pool, profile, project, revision)
        .await?
        .ok_or_else(ApiError::not_found)?;
    let manifest = revision_row.manifest.0;
    if !store::manifest_digest(&manifest)
        .is_ok_and(|digest| digest.as_slice() == revision_row.manifest_sha256)
    {
        return Err(ApiError::storage("verify project presentation manifest"));
    }
    let bucket = settings::read(&state.pool).await?.bucket(state)?;
    let manifest = Arc::new(manifest);
    let prefetched = prefetch(&bucket, manifest.clone(), &lease).await?;
    let mut embedded = with_codec(lease, move || {
        let data = metadata::read(&manifest, |key| open_cached(&prefetched, key));
        Ok(Embedded::from_metadata(&manifest, data, None))
    })
    .await?;
    embedded.legacy = true;
    store::cache_presentation(&state.pool, revision, &embedded).await?;
    Ok(embedded)
}

async fn prefetch(
    bucket: &Bucket,
    manifest: Arc<Manifest>,
    lease: &Lease,
) -> Result<Blobs, ApiError> {
    let relationships = manifest
        .parts()
        .iter()
        .find(|part| {
            part.path()
                .eq_ignore_ascii_case(metadata::RELATIONSHIPS_PATH)
        })
        .map(|part| part.digest());
    let mut cached = Blobs::new();
    if let Some(key) = relationships
        && let Some(bytes) = bucket.read_small_part(key, MAX_RELATIONSHIPS).await?
    {
        cached.insert(key, bytes);
    }
    let (keys, mut cached) = with_codec(lease.clone(), move || {
        let mut keys = metadata::candidate_parts(&manifest, |key| open_cached(&cached, key))
            .into_iter()
            .map(|part| part.digest())
            .collect::<Vec<_>>();
        keys.retain(|key| Some(*key) != relationships);
        Ok((keys, cached))
    })
    .await?;
    let mut remaining = MAX_PREFETCH;
    for key in keys {
        if let Entry::Vacant(entry) = cached.entry(key)
            && let Some(bytes) = bucket.read_small_part(key, remaining.min(MAX_PART)).await?
        {
            remaining -= bytes.len() as u64;
            entry.insert(bytes);
        }
        if remaining == 0 {
            break;
        }
    }
    Ok(cached)
}

type Blobs = BTreeMap<BlobKey, Vec<u8>>;

fn open_cached(cached: &Blobs, key: BlobKey) -> io::Result<Cursor<&[u8]>> {
    cached
        .get(&key)
        .map(|bytes| Cursor::new(bytes.as_slice()))
        .ok_or_else(|| io::ErrorKind::NotFound.into())
}
