//! Select Storage versions for committed Library records and resumable tier
//! copies from the installation image. Never consult the live pool here.

use std::collections::BTreeMap;

use prism3d_contracts::snapshots_v1::SnapshotError;
use prism3d_contracts::storage::objects_v1::{Content, ObjectRef, VERSION};
use prism3d_snapshots::View;
use sea_query::{Expr, ExprTrait, JoinType, Order, Query, SelectStatement};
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
    let mut references = Vec::new();
    if lineage.is_some() {
        committed(&mut view, &mut locations).await?;
        for (location, inventory) in locations {
            inventory
                .resolve(&mut view, location, &mut references)
                .await?;
        }
    }
    tier_copies(&mut view, lineage, &mut references).await?;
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

#[derive(sqlx::FromRow)]
struct TierInput {
    pending: Option<bool>,
    digest: Vec<u8>,
    size: Option<i64>,
    object_id: Option<Uuid>,
}

impl TierInput {
    fn published(self) -> Result<Option<ObjectRef>, SnapshotError> {
        if self.pending != Some(true) || self.digest.len() != 32 {
            return Err(SnapshotError::Unverified);
        }
        // Admission protects the digest before a copy or even an intent exists.
        let Some(object) = self.object_id else {
            return Ok(None);
        };
        let size = self.size.ok_or(SnapshotError::Unverified)?;
        managed::publication((self.digest, size, object))
            .map(Some)
            .map_err(unverified)
    }
}

fn tier_inputs() -> SelectStatement {
    // A destination need not have any committed records yet. Start at the
    // holds and keep broken links visible, even before the first write.
    Query::select()
        .distinct()
        .expr_as(
            Expr::col(("m", "switched"))
                .eq(false)
                .and(Expr::col(("l", "kind")).eq("managed")),
            "pending",
        )
        .columns([("i", "digest"), ("o", "size"), ("o", "object_id")])
        .from_as("project_tier_inputs", "i")
        .join_as(
            JoinType::LeftJoin,
            "project_tier_moves",
            "m",
            Expr::col(("i", "operation_id")).equals(("m", "operation_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            "project_storage_locations",
            "l",
            Expr::col(("m", "destination_id")).equals(("l", "id")),
        )
        .join_as(
            JoinType::LeftJoin,
            "project_managed_objects",
            "o",
            Expr::col(("o", "location_id"))
                .equals(("m", "destination_id"))
                .and(Expr::col(("o", "digest")).equals(("i", "digest"))),
        )
        .take()
}

async fn tier_copies(
    view: &mut View<'_>,
    lineage: Option<Uuid>,
    references: &mut Vec<ObjectRef>,
) -> Result<(), SnapshotError> {
    let inputs = view.all::<TierInput>(tier_inputs()).await?;
    if inputs.is_empty() {
        return Ok(());
    }
    lineage.ok_or(SnapshotError::Unverified)?;
    for input in inputs {
        references.extend(input.published()?);
    }
    // The same digest can name distinct publications at different locations,
    // but a copy must agree in size with the original and all other copies.
    references.sort_unstable_by_key(|r| (r.content.sha256, Uuid::from(r.object)));
    if references
        .array_windows()
        .any(|[a, b]| a.content.sha256 == b.content.sha256 && a.content.bytes != b.content.bytes)
    {
        return Err(SnapshotError::Unverified);
    }
    references.dedup();
    Ok(())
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
