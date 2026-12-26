//! Replay committed owner decisions only. No file listing, age-based
//! inference, direct removal or assumption that a missing receipt is safe.

use prism3d_contracts::storage::objects_v1::ReleaseRequest;

use super::store::retirement::{Pending, page};
use super::{ClipStorage, ClipStorageError, Duration, Pool, StorageError, Uuid, WriteStatus};

// Metadata operations only. Avoid holding up other releases on an outage.
const ATTEMPT: Duration = Duration::from_secs(15);
const INTERVAL: Duration = Duration::from_secs(10);

impl ClipStorage {
    pub(in crate::printers::timelapses) async fn retirements(&self, pool: &Pool) {
        let mut after = None;
        loop {
            tokio::select! {
                () = pool.close_event() => return,
                result = self.replay(pool, after) => match result {
                    Ok(cursor) => after = cursor,
                    Err(error) => tracing::warn!(%error, "cannot read timelapse retirements"),
                },
            }
            tokio::select! {
                () = pool.close_event() => return,
                () = tokio::time::sleep(INTERVAL) => (),
            }
        }
    }

    pub(in crate::printers::timelapses) async fn replay(
        &self,
        pool: &Pool,
        after: Option<Uuid>,
    ) -> sqlx::Result<Option<Uuid>> {
        let pending = page(pool, self.lineage, after).await?;
        let cursor = pending.last().map(|item| item.write_id);
        for item in pending {
            let result = tokio::time::timeout(ATTEMPT, self.retire(pool, item)).await;
            match result {
                Ok(Ok(())) => (),
                Ok(Err(error)) => tracing::warn!(%error, "timelapse retirement deferred"),
                Err(_elapsed) => tracing::warn!("timelapse retirement timed out"),
            }
        }
        Ok(cursor)
    }

    async fn retire(&self, pool: &Pool, mut item: Pending) -> Result<(), ClipStorageError> {
        let request = item.request()?;
        // Never reserve an unknown write to clean it up. Replaying a known
        // reservation checks the location and descriptor as well as the ID.
        self.port.write_status(&self.grant, request.id).await?;
        match self.port.reserve(&self.grant, request).await? {
            WriteStatus::Published(reference) => {
                if reference.content != request.content {
                    return Err(StorageError::Uncertain.into());
                }
                item.confirm(pool, self.lineage, reference).await?;
                let release = ReleaseRequest {
                    id: item.write_id.into(),
                    reference,
                };
                let _permit = self
                    .placement
                    .try_write()
                    .map_err(|_busy| StorageError::Conflict)?;
                self.port.release(&self.grant, release).await?;
            }
            WriteStatus::Reserved
            | WriteStatus::Staged
            | WriteStatus::Verified
            | WriteStatus::Abandoned => {
                if item.object_id.is_some() {
                    return Err(StorageError::Uncertain.into());
                }
                self.port.abandon(&self.grant, request.id).await?;
            }
        }
        item.acknowledge(pool, self.lineage).await?;
        Ok(())
    }
}
