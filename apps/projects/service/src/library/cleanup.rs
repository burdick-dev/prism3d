//! Removes stored bytes that nothing uses any more. It only considers files
//! that Projects itself recorded, and never lists a bucket to find others.
use std::collections::BTreeSet;
use std::time::Duration;

use sea_query::extension::postgres::PgFunc;
use sea_query::{
    Expr, ExprTrait, Func, LockBehavior, LockType, Order, PostgresQueryBuilder, Query,
    SelectStatement,
};
use sea_query_sqlx::SqlxBinder;
use sqlx::types::Json;
use sqlx::{AssertSqlSafe, PgExecutor, PgPool, PgTransaction};
use tokio::sync::oneshot;
use tokio::time::{Instant, MissedTickBehavior, interval_at, timeout};
use uuid::Uuid;

use super::managed::ManagedStorage;
use super::original::{Original, StagedFile};
use super::storage::Backend;
use super::worker::Watched;
use super::{ApiError, Library, accounting, settings, store};
use crate::three_mf::{BlobKey, Manifest};

const PERIOD: Duration = Duration::from_secs(60 * 60);
/// A stalled share must not hold up the other locations.
const SWEEP_TIMEOUT: Duration = Duration::from_secs(60);

const CLEANUP: &str = "project_storage_cleanup";
const LOCATIONS: &str = "project_storage_locations";
const ARTIFACTS: &str = "project_artifacts";
const RETENTION: &str = "project_artifact_retention";

type Blobs = BTreeSet<BlobKey>;

fn blobs(original: &Original, manifest: Option<&Manifest>) -> Blobs {
    manifest
        .into_iter()
        .flat_map(Manifest::blob_keys)
        .chain([original.sha256])
        .collect()
}

async fn record(
    db: impl PgExecutor<'_>,
    location: Uuid,
    blobs: &Blobs,
    hours: i32,
) -> Result<Uuid, sqlx::Error> {
    let blobs = serde_json::to_value(blobs).map_err(|error| sqlx::Error::Encode(error.into()))?;
    let (sql, args) = Query::insert()
        .into_table(CLEANUP)
        .columns(["id", "location_id", "blobs", "due_at"])
        .values_panic([
            Func::cust("gen_random_uuid").into(),
            Expr::val(location),
            Expr::val(blobs),
            due_after(hours),
        ])
        .returning_col("id")
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_one(db)
        .await
}

fn due_after(hours: i32) -> Expr {
    Expr::from(Func::cust("now")).add(Expr::cust_with_expr("make_interval(hours => $1)", hours))
}

/// Record what an upload is about to write, outside its transaction. If the
/// upload never commits, its leftovers are checked after 24 hours.
pub(super) async fn expect(
    pool: &PgPool,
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
    Ok(record(pool, location, &blobs, 24).await?)
}

/// Commit together with the records that use the bytes.
pub(super) async fn stored(tx: &mut PgTransaction<'_>, id: Uuid) -> Result<(), ApiError> {
    let (sql, args) = Query::delete()
        .from_table(CLEANUP)
        .and_where(Expr::col("id").eq(id))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// Record the old copies only in the transaction that switches placement.
/// Normal reachability checks still protect every shared or held object.
pub(super) async fn moved(
    tx: &mut PgTransaction<'_>,
    source: Uuid,
    contents: &Blobs,
) -> Result<(), ApiError> {
    record(&mut **tx, source, contents, 24).await?;
    Ok(())
}

/// A failed transfer can leave a verified publication at the target. The
/// writer's location reservation protects it while the move is in progress.
pub(super) async fn expect_copy(
    pool: &PgPool,
    target: Uuid,
    digest: BlobKey,
) -> Result<(), ApiError> {
    record(pool, target, &BTreeSet::from([digest]), 24).await?;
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
        for id in ids(pool, due_locations()).await {
            let result = self.locations.run(id, self.remove(id)).await;
            report(id, "remove unused files", result);
        }
        self.finish_pass(pool).await;
    }

    async fn finish_pass(&self, pool: &PgPool) {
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
        let mut tx = self.library.pool.begin().await?;
        let Some(locations) = settings::try_exclusive(&mut tx, location).await? else {
            return Ok(());
        };
        let (entries, blobs) = due(&mut tx, location).await?;
        let unused = accounting::unreferenced(&mut tx, &[location], blobs).await?;
        if let Some(backend) = backend {
            let removed = accounting::unreferenced(&mut tx, &locations, unused.clone()).await?;
            // Legacy S3 addresses may be aliases for one bucket. Keep those
            // blobs and look again later. Keep the lock until deletion answers.
            let deferred = &unused - &removed;
            backend.delete(removed).await?;
            if !deferred.is_empty() {
                record(&mut *tx, location, &deferred, 24).await?;
            }
        } else {
            // Storage releases the exact object at this location. Another
            // location retaining the same digest cannot keep this reference alive.
            ManagedStorage::queue_release(&mut tx, location, unused)
                .await
                .map_err(ApiError::storage_cause("journal Library release"))?;
        }
        let (sql, args) = Query::delete()
            .from_table(CLEANUP)
            .and_where(Expr::col("id").eq(PgFunc::any(entries)))
            .build_sqlx(PostgresQueryBuilder);
        sqlx::query_with(AssertSqlSafe(sql), args)
            .execute(&mut *tx)
            .await?;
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

fn due_locations() -> SelectStatement {
    Query::select()
        .distinct()
        .column((CLEANUP, "location_id"))
        .from(CLEANUP)
        .inner_join(
            LOCATIONS,
            Expr::col((LOCATIONS, "id")).equals((CLEANUP, "location_id")),
        )
        .and_where(Expr::col((CLEANUP, "due_at")).lte(Func::cust("now")))
        .take()
}

/// Removing a location leaves its files alone.
async fn forget(pool: &PgPool) -> Result<(), sqlx::Error> {
    let location = Query::select()
        .expr(1_i32)
        .from(LOCATIONS)
        .and_where(Expr::col("id").equals((CLEANUP, "location_id")))
        .take();
    let (sql, args) = Query::delete()
        .from_table(CLEANUP)
        .and_where(Expr::not_exists(location))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(pool)
        .await?;
    Ok(())
}

async fn ids(pool: &PgPool, query: SelectStatement) -> Vec<Uuid> {
    let (sql, args) = query.build_sqlx(PostgresQueryBuilder);
    match sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_all(pool)
        .await
    {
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
async fn release(pool: &PgPool, id: Uuid) -> Result<(), ApiError> {
    let mut tx = pool.begin().await?;
    let (sql, args) = Query::select()
        .columns(["location_id", "original", "manifest", "manifest_sha256"])
        .from(ARTIFACTS)
        .and_where(Expr::col("id").eq(id))
        .and_where(Expr::col("location_id").is_not_null())
        .lock_with_behavior(LockType::Update, LockBehavior::SkipLocked)
        .build_sqlx(PostgresQueryBuilder);
    let expired: Option<Expired> = sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_optional(&mut *tx)
        .await?;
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
    let (sql, args) = Query::update()
        .table(ARTIFACTS)
        .value("location_id", None::<Uuid>)
        .and_where(Expr::col("id").eq(id))
        .and_where(Expr::exists(removed))
        .build_sqlx(PostgresQueryBuilder);
    let released = sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut *tx)
        .await?;
    if released.rows_affected() == 0 {
        return Ok(());
    }
    let blobs = blobs(&expired.original, manifest);
    record(&mut *tx, expired.location_id, &blobs, 0).await?;
    tx.commit().await?;
    Ok(())
}

async fn due(tx: &mut PgTransaction<'_>, location: Uuid) -> Result<(Vec<Uuid>, Blobs), ApiError> {
    let (sql, args) = Query::select()
        .columns(["id", "blobs"])
        .from(CLEANUP)
        .and_where(Expr::col("location_id").eq(location))
        .and_where(Expr::col("due_at").lte(Func::cust("now")))
        .order_by("due_at", Order::Asc)
        .order_by("id", Order::Asc)
        .limit(100)
        .build_sqlx(PostgresQueryBuilder);
    let rows: Vec<(Uuid, Json<Blobs>)> = sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_all(&mut **tx)
        .await?;
    let (entries, blobs): (Vec<_>, Vec<_>) = rows.into_iter().unzip();
    Ok((
        entries,
        blobs.into_iter().flat_map(|blobs| blobs.0).collect(),
    ))
}
