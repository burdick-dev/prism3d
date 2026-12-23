//! Referenced payloads, not disk space or a deletion plan. Projects store
//! originals and decoded package parts in the same per-location namespace.
mod removal;

use std::collections::{BTreeMap, BTreeSet};

use axum::Json;
use axum::extract::{Path, State, rejection::PathRejection};
use futures_util::{TryStreamExt, stream::BoxStream};
use serde::{Deserialize, Serialize};
use sqlx::{PgPool, PgTransaction, types::Json as DbJson};
use uuid::Uuid;

use super::{ApiError, Library, original::Original, store};
use crate::Profile;
use crate::three_mf::{BlobKey, Manifest};
pub use removal::{Blocker, Preview, Removal, preview};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("storage location or selection not found")]
    NotFound,
    #[error("inconsistent stored payload metadata")]
    Invalid,
    #[error("storage accounting query failed")]
    Database(#[from] sqlx::Error),
}

/// Each digest contributes at most once, even when several paths in one
/// package have identical content. Shared bytes are a subset, not a surcharge.
#[derive(Debug, Default, Serialize)]
pub struct Totals {
    pub blob_count: u64,
    pub payload_bytes: u64,
    pub shared_bytes: u64,
}

#[derive(Deserialize)]
pub(super) struct Selection {
    id: Uuid,
    revision: Option<Uuid>,
}

#[derive(Serialize)]
pub(super) struct Report {
    location_id: Uuid,
    generation: i64,
    project: Totals,
    #[serde(skip_serializing_if = "Option::is_none")]
    branch: Option<Totals>,
    #[serde(skip_serializing_if = "Option::is_none")]
    revision: Option<Totals>,
}

#[derive(sqlx::FromRow)]
struct Input {
    original: Option<DbJson<Original>>,
    manifest: Option<DbJson<Manifest>>,
    manifest_sha256: Option<Vec<u8>>,
    in_branch: bool,
    selected: bool,
}

struct Blob {
    size: u64,
    sole_input: Option<usize>,
    in_branch: bool,
    selected: bool,
    outside_selection: bool,
}

#[derive(Default)]
struct Inventory(BTreeMap<BlobKey, Blob>);

impl Inventory {
    // Stream one manifest at a time. The row ordinal distinguishes independent
    // owners without retaining private IDs or assuming artifact and revision
    // UUIDs share a namespace.
    async fn read(mut rows: BoxStream<'_, Result<Input, sqlx::Error>>) -> Result<Self, Error> {
        let mut inventory = Self::default();
        let mut ordinal = 0;
        while let Some(input) = rows.try_next().await? {
            inventory.record(ordinal, input)?;
            ordinal += 1;
        }
        Ok(inventory)
    }

    fn record(&mut self, ordinal: usize, input: Input) -> Result<(), Error> {
        let manifest = input.manifest.as_deref();
        store::verify_manifest(manifest, input.manifest_sha256.as_deref())
            .map_err(|_mismatch| Error::Invalid)?;
        let original = input.original.iter().map(|o| (o.sha256, o.size));
        let parts = manifest
            .into_iter()
            .flat_map(Manifest::parts)
            .map(|p| (p.digest(), p.size()));
        for (key, size) in original.chain(parts) {
            let blob = self.0.entry(key).or_insert(Blob {
                size,
                sole_input: Some(ordinal),
                in_branch: false,
                selected: false,
                outside_selection: false,
            });
            if blob.size != size {
                return Err(Error::Invalid);
            }
            if blob.sole_input != Some(ordinal) {
                blob.sole_input = None;
            }
            blob.in_branch |= input.in_branch;
            blob.selected |= input.selected;
            blob.outside_selection |= !input.selected;
        }
        Ok(())
    }

    fn totals(&self, include: impl Fn(&Blob) -> bool) -> Result<Totals, Error> {
        let mut totals = Totals::default();
        for blob in self.0.values().filter(|blob| include(blob)) {
            totals.blob_count += 1;
            totals.payload_bytes = totals
                .payload_bytes
                .checked_add(blob.size)
                .ok_or(Error::Invalid)?;
            if blob.sole_input.is_none() {
                totals.shared_bytes += blob.size;
            }
        }
        Ok(totals)
    }
}

async fn snapshot(pool: &PgPool) -> Result<PgTransaction<'static>, sqlx::Error> {
    let mut tx = pool.begin().await?;
    sqlx::query("set transaction isolation level repeatable read, read only")
        .execute(&mut *tx)
        .await?;
    Ok(tx)
}

/// Trusted Projects operation only. Includes every private artifact and every
/// project at this location. Never expose this calculation to a project member.
pub async fn location(pool: &PgPool, id: Uuid) -> Result<Totals, Error> {
    let mut tx = snapshot(pool).await?;
    sqlx::query("select id from project_storage_locations where id=$1")
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Error::NotFound)?;
    let inventory = inventory_at(&mut tx, &[id], &[], None).await?;
    tx.commit().await?;
    inventory.totals(|_| true)
}

async fn inventory_at(
    tx: &mut PgTransaction<'_>,
    locations: &[Uuid],
    revisions: &[Uuid],
    artifact: Option<Uuid>,
) -> Result<Inventory, Error> {
    let rows = sqlx::query_as(
        "select r.original, r.manifest, r.manifest_sha256, false as in_branch,
                r.id in (select unnest($2::uuid[])) as selected
         from projects p join project_files f on f.project_id=p.id
         join project_file_revisions r on r.file_id=f.id where p.location_id=any($1)
         union all
         select original, manifest, manifest_sha256, false, id is not distinct from $3
         from project_artifacts where location_id=any($1)",
    )
    .bind(locations)
    .bind(revisions)
    .bind(artifact)
    .fetch(&mut **tx);
    Inventory::read(rows).await
}

/// The blobs that no revision or upload at these locations uses. The caller must
/// have shut out writers there. One unreadable record keeps everything.
pub(super) async fn unreferenced(
    tx: &mut PgTransaction<'_>,
    locations: &[Uuid],
    mut blobs: BTreeSet<BlobKey>,
) -> Result<BTreeSet<BlobKey>, ApiError> {
    let used = inventory_at(tx, locations, &[], None).await?;
    blobs.retain(|key| !used.0.contains_key(key));
    Ok(blobs)
}

impl From<Error> for ApiError {
    fn from(error: Error) -> Self {
        match error {
            Error::Database(error) => error.into(),
            Error::NotFound => Self::not_found(),
            Error::Invalid => Self::storage("account for immutable payloads"),
        }
    }
}

pub(super) async fn usage(
    State(state): State<Library>,
    profile: Profile,
    path: Result<Path<Selection>, PathRejection>,
) -> Result<Json<Report>, ApiError> {
    let Path(selection) = path.map_err(|_rejection| ApiError::not_found())?;
    let mut tx = snapshot(&state.pool).await?;
    let (location_id, generation) = sqlx::query_as(
        "select p.location_id, p.working_generation from projects p
         join project_members m on m.project_id=p.id
         where p.id=$1 and m.profile_id=$2 and ($3::uuid is null or exists (
             select from project_file_revisions r join project_files f on f.id=r.file_id
             where r.id=$3 and f.project_id=p.id))",
    )
    .bind(selection.id)
    .bind(profile.0)
    .bind(selection.revision)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(Error::NotFound)?;
    // Only edit parents belong to this line of work. Input and snapshot links
    // protect existing saves but don't add copies of their bytes.
    let rows = sqlx::query_as(
        "with recursive branch(id) as (
             select $2::uuid where $2 is not null
             union
             select r.parent_revision_id from branch b join project_file_revisions r on r.id=b.id
             where r.parent_revision_id is not null
         )
         select r.original, r.manifest, r.manifest_sha256,
                b.id is not null as in_branch, r.id is not distinct from $2 as selected
         from project_files f join project_file_revisions r on r.file_id=f.id
         left join branch b on b.id=r.id where f.project_id=$1",
    )
    .bind(selection.id)
    .bind(selection.revision)
    .fetch(&mut *tx);
    let inventory = Inventory::read(rows).await?;
    tx.commit().await?;
    Ok(Json(Report {
        location_id,
        generation,
        project: inventory.totals(|_| true)?,
        branch: selection
            .revision
            .map(|_| inventory.totals(|b| b.in_branch))
            .transpose()?,
        revision: selection
            .revision
            .map(|_| inventory.totals(|b| b.selected))
            .transpose()?,
    }))
}
