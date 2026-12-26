//! The installation image includes the whole journal, but only committed
//! Library records select Storage versions. Never consult the live pool here.

use std::collections::BTreeMap;

use prism3d_contracts::snapshots_v1::SnapshotError;
use prism3d_contracts::storage::objects_v1::{Content, ObjectRef, VERSION};
use prism3d_snapshots::View;
use sea_query::{Expr, ExprTrait, Order, Query};
use uuid::Uuid;

use super::{Input, Inventory, artifact_inputs, revision_inputs};
use crate::library::managed;
use crate::three_mf::BlobKey;

#[cfg(test)]
mod tests;

pub(crate) async fn snapshot(
    mut view: View<'_>,
    lineage: Option<Uuid>,
    has_external: bool,
) -> Result<Vec<ObjectRef>, SnapshotError> {
    let saved = view.all::<(Uuid, i32)>(managed::binding()).await?;
    let expected = lineage.map(|id| (id, i32::from(VERSION)));
    if saved != expected.as_slice() {
        return Err(SnapshotError::Diverged);
    }
    let mut locations = active_locations(&mut view, lineage.is_some()).await?;
    if !has_external
        && ((lineage.is_none() && !locations.is_empty()) || working_copies(&mut view).await?)
    {
        return Err(SnapshotError::ExportFailed);
    }
    if lineage.is_none() {
        return Ok(Vec::new());
    }
    committed(&mut view, &mut locations).await?;
    let mut references = Vec::new();
    for (location, inventory) in locations {
        inventory
            .resolve(&mut view, location, &mut references)
            .await?;
    }
    Ok(references)
}

async fn active_locations(
    view: &mut View<'_>,
    bound: bool,
) -> Result<BTreeMap<Uuid, Inventory>, SnapshotError> {
    let query = Query::select()
        .distinct()
        .column("location_id")
        .expr(Expr::col("kind").eq("managed"))
        .from("project_location_references")
        .left_join(
            "project_storage_locations",
            Expr::col("location_id").equals("id"),
        )
        .and_where(Expr::col("location_id").is_not_null())
        .take();
    let mut locations = BTreeMap::new();
    for (location, managed) in view.all::<(Uuid, Option<bool>)>(query).await? {
        if managed != Some(bound) {
            return Err(SnapshotError::Unverified);
        }
        locations.insert(location, Inventory::default());
    }
    Ok(locations)
}

async fn working_copies(view: &mut View<'_>) -> Result<bool, SnapshotError> {
    // Path reservations survive moves and can precede a directory receipt.
    for table in ["project_working_directories", "project_working_paths"] {
        let query = Query::select()
            .column("project_id")
            .from(table)
            .limit(1)
            .take();
        if !view.all::<(Uuid,)>(query).await?.is_empty() {
            return Ok(true);
        }
    }
    Ok(false)
}

#[derive(sqlx::FromRow)]
struct Record {
    id: Uuid,
    location_id: Option<Uuid>,
    #[sqlx(flatten)]
    input: Input,
}

async fn committed(
    view: &mut View<'_>,
    locations: &mut BTreeMap<Uuid, Inventory>,
) -> Result<(), SnapshotError> {
    // A single package can contain thousands of parts. Bound the number of
    // decoded manifests retained at once, paging each ID namespace separately.
    const PAGE: u64 = 32;
    let mut ordinal = 0;
    for (mut query, source, location) in [
        (revision_inputs(Expr::val(false)), "r", "p"),
        (
            artifact_inputs(None),
            "project_artifacts",
            "project_artifacts",
        ),
    ] {
        let id = (source, "id");
        query
            .column(id)
            .column((location, "location_id"))
            .order_by(id, Order::Asc)
            .limit(PAGE);
        let mut after = None;
        loop {
            let mut page = query.clone();
            if let Some(previous) = after {
                page.and_where(Expr::col(id).gt(previous));
            }
            let records = view.all::<Record>(page).await?;
            let Some(last) = records.last() else { break };
            after = Some(last.id);
            for record in records {
                let inventory = record
                    .location_id
                    .and_then(|id| locations.get_mut(&id))
                    .ok_or(SnapshotError::Unverified)?;
                inventory
                    .record(ordinal, record.input)
                    .map_err(unverified)?;
                ordinal += 1;
            }
        }
    }
    Ok(())
}

fn unverified(error: impl std::fmt::Display) -> SnapshotError {
    tracing::warn!(%error, "Cannot verify Projects snapshot inventory");
    SnapshotError::Unverified
}

impl Inventory {
    async fn resolve(
        self,
        view: &mut View<'_>,
        location: Uuid,
        references: &mut Vec<ObjectRef>,
    ) -> Result<(), SnapshotError> {
        let keys: Vec<_> = self.0.keys().copied().collect();
        for batch in keys.chunks(managed::DIGEST_BATCH) {
            // Both backends compare binary digests in byte order, as does
            // accounting's BlobKey. Check one exact version for each key.
            let mut query = managed::published(location.into(), batch);
            query.order_by("digest", Order::Asc);
            let rows = view.all(query).await?;
            // (location, digest) is unique. An unfinished write or a missing
            // publication must fail the whole capture, not shorten the list.
            if rows.len() != batch.len() {
                return Err(SnapshotError::Unverified);
            }
            for (key, row) in batch.iter().zip(rows) {
                let reference = managed::publication(row).map_err(unverified)?;
                references.push(self.verify(*key, reference)?);
            }
        }
        Ok(())
    }

    fn verify(&self, key: BlobKey, reference: ObjectRef) -> Result<ObjectRef, SnapshotError> {
        let blob = self.0.get(&key).ok_or(SnapshotError::Unverified)?;
        let expected = Content {
            sha256: key.bytes(),
            bytes: blob.size,
        };
        if reference.content != expected {
            return Err(SnapshotError::Unverified);
        }
        Ok(reference)
    }
}
