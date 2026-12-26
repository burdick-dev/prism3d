use prism3d_contracts::snapshots_v1::SnapshotError;
use prism3d_contracts::storage::objects_v1::{Content, ObjectRef, VERSION};
use prism3d_snapshots::View;
use sea_query::{Expr, ExprTrait, JoinType, Query};
use uuid::Uuid;

use super::{HISTORY, MEDIA};
use crate::printers::timelapses::{ClipStorage, MAX_VIDEO};

#[cfg(test)]
mod tests;

impl ClipStorage {
    /// Select the managed clips committed in the exported Machines image.
    ///
    /// # Errors
    /// Reject a mismatched Storage binding or any unverified clip link.
    pub(crate) async fn inventory(
        mut view: View<'_>,
        lineage: Option<Uuid>,
    ) -> Result<Vec<ObjectRef>, SnapshotError> {
        let history = Query::select()
            .columns(["singleton", "lineage", "contract_version"])
            .from(HISTORY)
            .take();
        let bindings: Vec<(i32, Uuid, i32)> = view.all(history).await?;
        let expected = lineage.map(|id| (1, id, i32::from(VERSION)));
        if bindings.as_slice() != expected.as_slice() {
            return Err(SnapshotError::Conflict);
        }

        // A copy can have another clip's source ID. Only the unique media
        // link commits a publication. Keep invalid links visible as NULLs.
        let links = Query::select()
            .columns(["media_id", "bytes", "sha256"])
            .from("timelapses")
            .join(
                JoinType::LeftJoin,
                MEDIA,
                Expr::col("media_id")
                    .equals("object_id")
                    .and(Expr::col("storage_id").eq(1_i32))
                    .and(Expr::col("retirement").eq(0_i16))
                    .and(Expr::col("state").eq("ready"))
                    .and(Expr::col("video").is_null()),
            )
            .and_where(Expr::col("media_id").is_not_null())
            .take();
        let rows: Vec<Link> = view.all(links).await?;
        if lineage.is_none() && !rows.is_empty() {
            return Err(SnapshotError::Unverified);
        }
        rows.into_iter().map(Link::reference).collect()
    }
}

#[derive(sqlx::FromRow)]
struct Link {
    media_id: Uuid,
    bytes: Option<i32>,
    sha256: Option<Vec<u8>>,
}

impl Link {
    fn reference(self) -> Result<ObjectRef, SnapshotError> {
        let (Some(bytes), Some(sha256)) = (self.bytes, self.sha256) else {
            return Err(SnapshotError::Unverified);
        };
        let bytes = u64::try_from(bytes).map_err(|_negative| SnapshotError::Unverified)?;
        if !(1..=MAX_VIDEO as u64).contains(&bytes) {
            return Err(SnapshotError::Unverified);
        }
        Ok(ObjectRef {
            object: self.media_id.into(),
            content: Content {
                bytes,
                sha256: sha256
                    .try_into()
                    .map_err(|_length| SnapshotError::Unverified)?,
            },
        })
    }
}
