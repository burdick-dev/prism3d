//! Removes stored bytes that nothing uses any more. It only considers files
//! that Projects itself recorded, and never lists a bucket to find others.
use std::collections::BTreeSet;
use std::time::Duration;

use sqlx::types::Json;
use sqlx::{PgPool, PgTransaction};
use tokio::sync::oneshot;
use tokio::time::{Instant, MissedTickBehavior, interval_at};
use uuid::Uuid;

use super::original::{Original, StagedFile};
#[cfg(any(target_os = "linux", target_os = "macos"))]
use super::storage::Backend;
use super::{ApiError, Library, accounting, settings, store};
use crate::three_mf::{BlobKey, Manifest};

const START_DELAY: Duration = Duration::from_secs(5 * 60);
const PERIOD: Duration = Duration::from_secs(60 * 60);

type Blobs = BTreeSet<BlobKey>;

fn blobs(original: &Original, manifest: Option<&Manifest>) -> Blobs {
    manifest
        .into_iter()
        .flat_map(Manifest::blob_keys)
        .chain([original.sha256])
        .collect()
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
    let id = Uuid::new_v4();
    sqlx::query(
        "insert into project_storage_cleanup(id,location_id,blobs,due_at)
         values ($1,$2,$3,now()+interval '24 hours')",
    )
    .bind(id)
    .bind(location)
    .bind(Json(blobs))
    .execute(pool)
    .await?;
    Ok(id)
}

/// Commit together with the records that use the bytes.
pub(super) async fn stored(tx: &mut PgTransaction<'_>, id: Uuid) -> Result<(), ApiError> {
    sqlx::query("delete from project_storage_cleanup where id=$1")
        .bind(id)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// Not reachable over HTTP. Several instances can run it at once.
#[derive(Clone)]
pub struct Cleanup(pub(super) Library);

impl Cleanup {
    /// Runs until `stop` is dropped, then finishes the current pass. Ending it
    /// halfway would release the locks while storage may still be deleting.
    pub async fn run(self, mut stop: oneshot::Receiver<()>) {
        let mut ticks = interval_at(Instant::now() + START_DELAY, PERIOD);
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
        let pool = &self.0.pool;
        for id in ids(pool, EXPIRED).await {
            report(id, "release expired upload", release(pool, id).await);
        }
        if let Err(error) = forget(pool).await {
            tracing::warn!(%error, "Projects cleanup could not drop old entries");
        }
        for id in ids(pool, DUE).await {
            report(id, "remove unused files", self.remove(id).await);
        }
        for id in ids(pool, FOLDERS).await {
            report(id, "remove partial files", self.sweep(id).await);
        }
    }

    /// Every writer holds its location row until its records commit. Taking
    /// that row exclusively means no write or new reference is in progress.
    async fn remove(&self, location: Uuid) -> Result<(), ApiError> {
        // Don't make uploads wait on the lock for a location that is offline.
        let backend = match settings::reader(&self.0, location).await {
            Ok(backend) if backend.available().await => backend,
            _ => return Ok(()),
        };
        let mut tx = self.0.pool.begin().await?;
        let Some(locations) = settings::try_exclusive(&mut tx, location).await? else {
            return Ok(());
        };
        let (entries, unused) = due(&mut tx, location).await?;
        let unused = accounting::unreferenced(&mut tx, &locations, unused).await?;
        // Keep the lock until storage answers. A late deletion must not reach
        // a file that a new upload has since stored or reused.
        backend.delete(unused).await?;
        sqlx::query("delete from project_storage_cleanup where id=any($1)")
            .bind(entries)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }

    async fn sweep(&self, location: Uuid) -> Result<(), ApiError> {
        let backend = settings::reader(&self.0, location).await?;
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        if let Backend::Filesystem(folder) = backend {
            folder.sweep().await?;
        }
        #[cfg(not(any(target_os = "linux", target_os = "macos")))]
        drop(backend);
        Ok(())
    }
}

const EXPIRED: &str = "select a.id from project_artifacts a
    join project_artifact_retention r on r.artifact_id=a.id
    where a.location_id is not null and r.state='removed'";
const DUE: &str = "select distinct c.location_id from project_storage_cleanup c
    join project_storage_locations l on l.id=c.location_id where c.due_at <= now()";
const FOLDERS: &str = "select id from project_storage_locations where kind='filesystem'";

/// Removing a location leaves its files alone.
async fn forget(pool: &PgPool) -> Result<(), sqlx::Error> {
    sqlx::query(
        "delete from project_storage_cleanup where not exists (
             select from project_storage_locations where id=location_id)",
    )
    .execute(pool)
    .await?;
    Ok(())
}

async fn ids(pool: &PgPool, query: &'static str) -> Vec<Uuid> {
    match sqlx::query_scalar(query).fetch_all(pool).await {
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
    let expired: Option<Expired> = sqlx::query_as(
        "select location_id, original, manifest, manifest_sha256 from project_artifacts
         where id=$1 and location_id is not null for update skip locked",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(expired) = expired else {
        return Ok(());
    };
    let manifest = expired.manifest.as_deref();
    store::verify_manifest(manifest, expired.manifest_sha256.as_deref())?;
    // A hold or recovery may have committed just before the lock. Only this
    // later statement is sure to see it.
    let released = sqlx::query(
        "update project_artifacts set location_id=null where id=$1 and exists (
             select from project_artifact_retention where artifact_id=$1 and state='removed')",
    )
    .bind(id)
    .execute(&mut *tx)
    .await?;
    if released.rows_affected() == 0 {
        return Ok(());
    }
    sqlx::query(
        "insert into project_storage_cleanup(id,location_id,blobs,due_at)
         values (gen_random_uuid(),$1,$2,now())",
    )
    .bind(expired.location_id)
    .bind(Json(blobs(&expired.original, manifest)))
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

async fn due(tx: &mut PgTransaction<'_>, location: Uuid) -> Result<(Vec<Uuid>, Blobs), ApiError> {
    let rows: Vec<(Uuid, Json<Blobs>)> = sqlx::query_as(
        "select id, blobs from project_storage_cleanup
         where location_id=$1 and due_at <= now() order by due_at, id limit 100",
    )
    .bind(location)
    .fetch_all(&mut **tx)
    .await?;
    let (entries, blobs): (Vec<_>, Vec<_>) = rows.into_iter().unzip();
    Ok((
        entries,
        blobs.into_iter().flat_map(|blobs| blobs.0).collect(),
    ))
}
