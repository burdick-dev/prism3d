use std::collections::{BTreeMap, BTreeSet, btree_map::Entry};
use std::io::{self, Cursor};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sqlx::types::Json;
use uuid::Uuid;

use super::Embedded;
use crate::library::{ApiError, Library, settings, storage::Backend, store, with_codec};
use crate::three_mf::{BlobKey, Manifest, Part, metadata};

const DETAIL_WAIT: Duration = Duration::from_secs(4);
const BACKFILL_TIMEOUT: Duration = Duration::from_secs(30);
const CONCURRENT_BACKFILLS: usize = 2;
const MAX_PREFETCH: u64 = 12 * 1024 * 1024;
const MAX_PART: u64 = 4 * 1024 * 1024 + 512 * 1024;
const MAX_RELATIONSHIPS: u64 = 72 * 1024;

#[derive(Clone, Default)]
pub(crate) struct Backfills(Arc<Mutex<BTreeSet<Uuid>>>);

impl Backfills {
    fn start(&self, revision: Uuid) -> Start {
        let Ok(mut active) = self.0.lock() else {
            return Start::Unavailable;
        };
        if active.contains(&revision) {
            return Start::Running;
        }
        if active.len() >= CONCURRENT_BACKFILLS {
            return Start::Unavailable;
        }
        active.insert(revision);
        Start::Started(Arc::new(Flight {
            active: self.clone(),
            revision,
        }))
    }
}

enum Start {
    Started(Arc<Flight>),
    Running,
    Unavailable,
}

struct Flight {
    active: Backfills,
    revision: Uuid,
}

impl Drop for Flight {
    fn drop(&mut self) {
        if let Ok(mut active) = self.active.0.lock() {
            active.remove(&self.revision);
        }
    }
}

/// Older revisions have no display projection. Opening one can add it without
/// altering the revision or downloading the complete archive.
pub(crate) async fn hydrate(
    state: &Library,
    profile: Uuid,
    mut project: store::Project,
) -> store::Project {
    if project.embedded.is_none() {
        let result = backfill(state, profile, project.id, project.revision_id).await;
        project.embedded = result.embedded.map(Json);
        project.details_pending = result.pending;
    }
    project.with_presentation()
}

#[derive(Default)]
struct BackfillResult {
    embedded: Option<Embedded>,
    pending: bool,
}

impl BackfillResult {
    fn pending() -> Self {
        Self {
            embedded: None,
            pending: true,
        }
    }
}

async fn backfill(state: &Library, profile: Uuid, project: Uuid, revision: Uuid) -> BackfillResult {
    let flight = match state.backfills.start(revision) {
        Start::Started(flight) => flight,
        Start::Running => return BackfillResult::pending(),
        Start::Unavailable => return BackfillResult::default(),
    };
    let state = state.clone();
    // The page may stop waiting, but the job can still populate Library. It has
    // its own deadline and slots, so it never consumes upload or download capacity.
    let job = tokio::spawn(async move {
        let reading = read_saved_details(&state, profile, project, &flight);
        tokio::time::timeout(BACKFILL_TIMEOUT, reading)
            .await
            .ok()?
            .ok()
    });
    wait_for_backfill(job).await
}

async fn wait_for_backfill(job: tokio::task::JoinHandle<Option<Embedded>>) -> BackfillResult {
    match tokio::time::timeout(DETAIL_WAIT, job).await {
        Ok(Ok(embedded)) => BackfillResult {
            embedded,
            pending: false,
        },
        Err(_) => BackfillResult::pending(),
        Ok(Err(_)) => BackfillResult::default(),
    }
}

async fn read_saved_details(
    state: &Library,
    profile: Uuid,
    project: Uuid,
    flight: &Arc<Flight>,
) -> Result<Embedded, ApiError> {
    let revision = flight.revision;
    let revision_row = store::revision(&state.pool, profile, project, revision)
        .await?
        .ok_or_else(ApiError::not_found)?;
    let manifest = revision_row.manifest.0;
    if !store::manifest_digest(&manifest)
        .is_ok_and(|digest| digest.as_slice() == revision_row.manifest_sha256)
    {
        return Err(ApiError::storage("verify project presentation manifest"));
    }
    let bucket = settings::reader(state, revision_row.location_id).await?;
    let manifest = Arc::new(manifest);
    let prefetched = prefetch(&bucket, manifest.clone(), flight).await?;
    let mut embedded = with_codec(flight.clone(), move || {
        let data = metadata::read(&manifest, |key| open_cached(&prefetched, key));
        Ok(Embedded::from_metadata(&manifest, data, None))
    })
    .await?;
    embedded.legacy = true;
    store::cache_presentation(&state.pool, revision, &embedded).await?;
    Ok(embedded)
}

async fn prefetch(
    bucket: &Backend,
    manifest: Arc<Manifest>,
    flight: &Arc<Flight>,
) -> Result<Blobs, ApiError> {
    let cached = read_relationships(bucket, &manifest).await?;
    let (parts, mut cached) = with_codec(flight.clone(), move || {
        let parts = metadata::candidate_parts(&manifest, |key| open_cached(&cached, key))
            .into_iter()
            .filter(|part| !is_relationships(part))
            .map(Candidate::from)
            .collect::<Vec<_>>();
        Ok((parts, cached))
    })
    .await?;
    let mut remaining = MAX_PREFETCH;
    for part in parts {
        remaining -= part.cache(bucket, &mut cached, remaining).await?;
        if remaining == 0 {
            break;
        }
    }
    Ok(cached)
}

async fn read_relationships(bucket: &Backend, manifest: &Manifest) -> Result<Blobs, ApiError> {
    let relationships = manifest
        .parts()
        .iter()
        .find(|part| is_relationships(part))
        .map(|part| part.digest());
    let mut cached = Blobs::new();
    if let Some(key) = relationships
        && let Some(bytes) = bucket.read_small_part(key, MAX_RELATIONSHIPS).await?
    {
        cached.insert(key, bytes);
    }
    Ok(cached)
}

fn is_relationships(part: &Part) -> bool {
    part.path()
        .eq_ignore_ascii_case(metadata::RELATIONSHIPS_PATH)
}

struct Candidate {
    key: BlobKey,
    model: bool,
}

impl From<&Part> for Candidate {
    fn from(part: &Part) -> Self {
        Self {
            key: part.digest(),
            model: part.path().to_ascii_lowercase().ends_with(".model"),
        }
    }
}

impl Candidate {
    async fn cache(
        self,
        bucket: &Backend,
        cached: &mut Blobs,
        remaining: u64,
    ) -> Result<u64, ApiError> {
        let Entry::Vacant(entry) = cached.entry(self.key) else {
            return Ok(0);
        };
        let Some(bytes) = self.read(bucket, remaining).await? else {
            return Ok(0);
        };
        let size = bytes.len() as u64;
        entry.insert(bytes);
        Ok(size)
    }

    async fn read(self, bucket: &Backend, remaining: u64) -> Result<Option<Vec<u8>>, ApiError> {
        if self.model {
            let limit = remaining.min(metadata::COMPRESSED_MODEL_PREFIX_LIMIT);
            return bucket.read_part_prefix(self.key, limit).await.map(Some);
        }
        bucket
            .read_small_part(self.key, remaining.min(MAX_PART))
            .await
    }
}

type Blobs = BTreeMap<BlobKey, Vec<u8>>;

fn open_cached(cached: &Blobs, key: BlobKey) -> io::Result<Cursor<&[u8]>> {
    cached
        .get(&key)
        .map(|bytes| Cursor::new(bytes.as_slice()))
        .ok_or_else(|| io::ErrorKind::NotFound.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_full_backfill_pool_distinguishes_running_from_unavailable() {
        let pool = Backfills::default();
        let existing = Uuid::new_v4();
        let first = pool.start(existing);
        let second = pool.start(Uuid::new_v4());
        assert!(matches!(first, Start::Started(_)));
        assert!(matches!(second, Start::Started(_)));
        assert!(matches!(pool.start(existing), Start::Running));
        assert!(matches!(pool.start(Uuid::new_v4()), Start::Unavailable));
        drop(first);
        assert!(matches!(pool.start(existing), Start::Started(_)));
    }
}
