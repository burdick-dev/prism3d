//! Removes stored bytes that nothing uses any more. It only considers files
//! that Projects itself recorded, and never lists a bucket to find others.
use std::collections::BTreeSet;
use std::time::Duration;

use sea_query::{
    Expr, ExprTrait, InsertStatement, LockBehavior, LockType, Order, Query, SelectStatement,
};
use sqlx::types::Json;
use tokio::sync::oneshot;
use tokio::time::{Instant, MissedTickBehavior, interval_at, timeout};
use uuid::Uuid;

use super::managed::ManagedStorage;
use super::original::{Original, StagedFile};
use super::storage::Backend;
use super::worker::Watched;
use super::{ApiError, Library, accounting, settings, store};
use crate::database::{Pool, Transaction, expressions, query_pool, query_tx};
use crate::three_mf::{BlobKey, Manifest};

const PERIOD: Duration = Duration::from_secs(60 * 60);
/// A stalled share must not hold up the other locations.
const SWEEP_TIMEOUT: Duration = Duration::from_secs(60);

const CLEANUP: &str = "project_storage_cleanup";
const LOCATIONS: &str = "project_storage_locations";
const ARTIFACTS: &str = "project_artifacts";
const RETENTION: &str = "project_artifact_retention";
const GRACE_HOURS: i32 = 24;

type Blobs = BTreeSet<BlobKey>;

fn blobs(original: &Original, manifest: Option<&Manifest>) -> Blobs {
    manifest
        .into_iter()
        .flat_map(Manifest::blob_keys)
        .chain([original.sha256])
        .collect()
}

fn journal(
    location: Uuid,
    blobs: &Blobs,
    due_at: Expr,
) -> Result<(Uuid, InsertStatement), sqlx::Error> {
    let id = Uuid::new_v4();
    let blobs = serde_json::to_value(blobs).map_err(|error| sqlx::Error::Encode(error.into()))?;
    let query = Query::insert()
        .into_table(CLEANUP)
        .columns(["id", "location_id", "blobs", "due_at"])
        .values_panic([Expr::val(id), Expr::val(location), Expr::val(blobs), due_at])
        .take();
    Ok((id, query))
}

async fn record_pending(pool: &Pool, location: Uuid, blobs: &Blobs) -> Result<Uuid, ApiError> {
    let (id, query) = journal(
        location,
        blobs,
        expressions::after_hours(pool.engine(), GRACE_HOURS),
    )?;
    query_pool!(pool, query, query_with, execute)?;
    Ok(id)
}

async fn record_in(
    tx: &mut Transaction<'_>,
    location: Uuid,
    blobs: &Blobs,
    due_at: Expr,
) -> Result<(), ApiError> {
    let (_, query) = journal(location, blobs, due_at)?;
    query_tx!(tx, query, query_with, execute)?;
    Ok(())
}

/// Record what an upload is about to write, outside its transaction. If the
/// upload never commits, its leftovers are checked after 24 hours.
pub(super) async fn expect(
    pool: &Pool,
    location: Uuid,
    files: impl IntoIterator<Item = &StagedFile>,
) -> Result<Uuid, ApiError> {
    let blobs: Blobs = files
        .into_iter()
        .flat_map(|file| {
            let manifest = file.parts.as_ref().map(|parts| parts.manifest());
            blobs(&file.original, manifest)
        })
        .collect();
    record_pending(pool, location, &blobs).await
}

/// Commit together with the records that use the bytes.
pub(super) async fn stored(tx: &mut Transaction<'_>, id: Uuid) -> Result<(), ApiError> {
    let query = Query::delete()
        .from_table(CLEANUP)
        .and_where(Expr::col("id").eq(id))
        .take();
    query_tx!(tx, query, query_with, execute)?;
    Ok(())
}

/// Record the old copies only in the transaction that switches placement.
/// Normal reachability checks still protect every shared or held object.
pub(super) async fn moved(
    tx: &mut Transaction<'_>,
    source: Uuid,
    contents: &Blobs,
) -> Result<(), ApiError> {
    let due_at = tx.after_hours(GRACE_HOURS);
    record_in(tx, source, contents, due_at).await
}

/// A failed transfer can leave a verified publication at the target. The
/// writer's location reservation protects it while the move is in progress.
pub(super) async fn expect_copy(
    pool: &Pool,
    target: Uuid,
    digest: BlobKey,
) -> Result<(), ApiError> {
    record_pending(pool, target, &BTreeSet::from([digest])).await?;
    Ok(())
}

/// Not reachable over HTTP. Several instances can run it at once.
#[derive(Clone)]
pub struct Cleanup {
    library: Library,
    locations: Watched,
}

impl Cleanup {
    pub const START_DELAY: Duration = Duration::from_secs(5 * 60);

    pub(super) fn new(library: Library) -> Self {
        Self {
            library,
            locations: Watched::default(),
        }
    }

    /// Runs until `stop` is dropped, then finishes the current pass. Ending it
    /// halfway would release the locks while storage may still be deleting.
    pub async fn run(self, delay: Duration, mut stop: oneshot::Receiver<()>) {
        let mut ticks = interval_at(Instant::now() + delay, PERIOD);
        ticks.set_missed_tick_behavior(MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                _ = &mut stop => return,
                _ = ticks.tick() => self.pass().await,
            }
        }
    }

    /// One failure never stops the rest. Whatever is left waits for the next pass.
    pub async fn pass(&self) {
        let pool = &self.library.pool;
        for id in ids(pool, expired_artifacts()).await {
            report(id, "release expired upload", release(pool, id).await);
        }
        if let Err(error) = forget(pool).await {
            tracing::warn!(%error, "Projects cleanup could not drop old entries");
        }
        for id in ids(pool, due_locations(expressions::now(pool.engine()))).await {
            let result = self.locations.run(id, self.remove(id)).await;
            report(id, "remove unused files", result);
        }
        self.finish_pass(pool).await;
    }

    async fn finish_pass(&self, pool: &Pool) {
        if let Some(storage) = &self.library.managed_storage {
            if let Err(error) = storage.replay_releases(pool).await {
                tracing::warn!(%error, "Projects cleanup could not replay Storage releases");
            }
            return;
        }
        let folders = Query::select()
            .column("id")
            .from(LOCATIONS)
            .and_where(Expr::col("kind").eq("filesystem"))
            .take();
        for id in ids(pool, folders).await {
            let result = self.locations.run(id, self.sweep(id)).await;
            report(id, "remove partial files", result);
        }
    }

    async fn online(&self, location: Uuid) -> Result<Backend, ApiError> {
        let backend = settings::reader(&self.library, location).await?;
        match timeout(settings::PROBE_TIMEOUT, backend.available()).await {
            Ok(true) => Ok(backend),
            Ok(false) | Err(_) => Err(ApiError::storage("reach a location to clean up")),
        }
    }

    /// Every writer holds its location row until its records commit. Taking
    /// that row exclusively means no write or new reference is in progress.
    async fn remove(&self, location: Uuid) -> Result<(), ApiError> {
        // Don't make uploads wait on the lock for a location that is offline.
        let backend = if self.library.managed_storage.is_none() {
            Some(self.online(location).await?)
        } else {
            None
        };
        let Some(mut tx) = self.library.pool.try_begin().await? else {
            return Ok(());
        };
        let Some(locations) = settings::try_exclusive(&mut tx, location).await? else {
            return Ok(());
        };
        let (entries, blobs) = due(&mut tx, location).await?;
        let mut unused = accounting::unreferenced(&mut tx, &[location], blobs).await?;
        if let Some(backend) = backend {
            let removed = accounting::unreferenced(&mut tx, &locations, unused.clone()).await?;
            // Legacy S3 addresses may be aliases for one bucket. Keep those
            // blobs and look again later. Keep the lock until deletion answers.
            let deferred = &unused - &removed;
            backend.delete(removed).await?;
            if !deferred.is_empty() {
                moved(&mut tx, location, &deferred).await?;
            }
        } else {
            // A move may have filled the destination, then stopped before
            // switching. Do not abandon its exact copies on the grace timer.
            let pending = super::managed::pending_inputs(&mut tx, location, &unused).await?;
            if !pending.is_empty() {
                moved(&mut tx, location, &pending).await?;
                unused = &unused - &pending;
            }
            // Storage releases the exact object at this location. Another
            // location retaining the same digest cannot keep this reference alive.
            ManagedStorage::queue_release(&mut tx, location, unused)
                .await
                .map_err(ApiError::storage_cause("journal Library release"))?;
        }
        let delete = Query::delete()
            .from_table(CLEANUP)
            .and_where(Expr::col("id").is_in(entries))
            .take();
        query_tx!(&mut tx, delete, query_with, execute)?;
        tx.commit().await?;
        Ok(())
    }

    async fn sweep(&self, location: Uuid) -> Result<(), ApiError> {
        let backend = self.online(location).await?;
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        if let Backend::Filesystem(folder) = backend {
            timeout(SWEEP_TIMEOUT, folder.sweep())
                .await
                .map_err(ApiError::storage_cause("time out removing partial files"))??;
        }
        #[cfg(not(any(target_os = "linux", target_os = "macos")))]
        drop(backend);
        Ok(())
    }
}

fn expired_artifacts() -> SelectStatement {
    Query::select()
        .column((ARTIFACTS, "id"))
        .from(ARTIFACTS)
        .inner_join(
            RETENTION,
            Expr::col((RETENTION, "artifact_id")).equals((ARTIFACTS, "id")),
        )
        .and_where(Expr::col((ARTIFACTS, "location_id")).is_not_null())
        .and_where(Expr::col((RETENTION, "state")).eq("removed"))
        .take()
}

fn due_locations(now: Expr) -> SelectStatement {
    Query::select()
        .distinct()
        .column((CLEANUP, "location_id"))
        .from(CLEANUP)
        .inner_join(
            LOCATIONS,
            Expr::col((LOCATIONS, "id")).equals((CLEANUP, "location_id")),
        )
        .and_where(Expr::col((CLEANUP, "due_at")).lte(now))
        .take()
}

/// Removing a location leaves its files alone.
async fn forget(pool: &Pool) -> Result<(), sqlx::Error> {
    let location = Query::select()
        .expr(1_i32)
        .from(LOCATIONS)
        .and_where(Expr::col("id").equals((CLEANUP, "location_id")))
        .take();
    let query = Query::delete()
        .from_table(CLEANUP)
        .and_where(Expr::not_exists(location))
        .take();
    query_pool!(pool, query, query_with, execute)?;
    Ok(())
}

async fn ids(pool: &Pool, query: SelectStatement) -> Vec<Uuid> {
    match query_pool!(pool, query, query_scalar_with, fetch_all) {
        Ok(ids) => ids,
        Err(error) => {
            tracing::warn!(%error, "Projects cleanup could not read its work");
            Vec::new()
        }
    }
}

fn report(id: Uuid, step: &'static str, result: Result<(), ApiError>) {
    if let Err(error) = result {
        tracing::warn!(%id, step, reason = error.1, "Projects cleanup will try again");
    }
}

#[derive(sqlx::FromRow)]
struct Expired {
    location_id: Uuid,
    original: Json<Original>,
    manifest: Option<Json<Manifest>>,
    manifest_sha256: Option<Vec<u8>>,
}

/// Give up the upload's claim on its bytes for good. Its row remains, so a
/// delayed retry is still refused.
async fn release(pool: &Pool, id: Uuid) -> Result<(), ApiError> {
    let Some(mut tx) = pool.try_begin().await? else {
        return Ok(());
    };
    let query = Query::select()
        .columns(["location_id", "original", "manifest", "manifest_sha256"])
        .from(ARTIFACTS)
        .and_where(Expr::col("id").eq(id))
        .and_where(Expr::col("location_id").is_not_null())
        .lock_with_behavior(LockType::Update, LockBehavior::SkipLocked)
        .take();
    let expired: Option<Expired> = query_tx!(&mut tx, query, query_as_with, fetch_optional)?;
    let Some(expired) = expired else {
        return Ok(());
    };
    let manifest = expired.manifest.as_deref();
    store::verify_manifest(manifest, expired.manifest_sha256.as_deref())?;
    // A hold or recovery may have committed just before the lock. Only this
    // later statement is sure to see it.
    let removed = Query::select()
        .expr(1_i32)
        .from(RETENTION)
        .and_where(Expr::col("artifact_id").eq(id))
        .and_where(Expr::col("state").eq("removed"))
        .take();
    let query = Query::update()
        .table(ARTIFACTS)
        .value("location_id", None::<Uuid>)
        .and_where(Expr::col("id").eq(id))
        .and_where(Expr::exists(removed))
        .take();
    let released = query_tx!(&mut tx, query, query_with, execute)?;
    if released.rows_affected() == 0 {
        return Ok(());
    }
    let blobs = blobs(&expired.original, manifest);
    let due_at = tx.now();
    record_in(&mut tx, expired.location_id, &blobs, due_at).await?;
    tx.commit().await?;
    Ok(())
}

async fn due(tx: &mut Transaction<'_>, location: Uuid) -> Result<(Vec<Uuid>, Blobs), ApiError> {
    let query = Query::select()
        .columns(["id", "blobs"])
        .from(CLEANUP)
        .and_where(Expr::col("location_id").eq(location))
        .and_where(Expr::col("due_at").lte(tx.now()))
        .order_by("due_at", Order::Asc)
        .order_by("id", Order::Asc)
        .limit(100)
        .take();
    let rows: Vec<(Uuid, Json<Blobs>)> = query_tx!(tx, query, query_as_with, fetch_all)?;
    let (entries, blobs): (Vec<_>, Vec<_>) = rows.into_iter().unzip();
    Ok((
        entries,
        blobs.into_iter().flat_map(|blobs| blobs.0).collect(),
    ))
}
