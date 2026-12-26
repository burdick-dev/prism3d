//! Referenced payloads, not disk space or a deletion plan. Projects store
//! originals and decoded package parts in the same per-location namespace.
mod removal;
mod snapshot;

use std::collections::{BTreeMap, BTreeSet};

use axum::Json;
use axum::extract::{Path, State, rejection::PathRejection};
use futures_util::{TryStreamExt, stream::BoxStream};
use sea_query::{
    CommonTableExpression, Expr, ExprTrait, JoinType, Query, SelectStatement, UnionType, WithClause,
};
use serde::{Deserialize, Serialize};
use sqlx::types::Json as DbJson;
use uuid::Uuid;

use super::{ApiError, Library, original::Original, store};
use crate::Profile;
use crate::database::{Pool, Transaction, query_tx};
use crate::three_mf::{BlobKey, Manifest};
pub use removal::{Blocker, Preview, Removal, preview};
pub(crate) use snapshot::snapshot;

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

/// Counts referenced payloads at a location, including all private artifacts
/// and projects. Never expose this trusted calculation to a project member.
///
/// # Errors
/// Returns an error if the location is missing, stored payload metadata is
/// inconsistent, or the database read fails.
pub async fn location(pool: &Pool, id: Uuid) -> Result<Totals, Error> {
    let mut tx = pool.read().await?;
    let query = Query::select()
        .column("id")
        .from("project_storage_locations")
        .and_where(Expr::col("id").eq(id))
        .take();
    query_tx!(&mut tx, query, query_with, fetch_optional)?.ok_or(Error::NotFound)?;
    let inventory = inventory_at(&mut tx, &[id], None, None).await?;
    tx.commit().await?;
    inventory.totals(|_| true)
}

// These IDs are non-null; an absent selection should always produce false.
fn matches_id(column: Expr, id: Option<Uuid>) -> Expr {
    id.map_or_else(|| Expr::val(false), |id| column.eq(id))
}

async fn inventory_at(
    tx: &mut Transaction<'_>,
    locations: &[Uuid],
    revisions: Option<SelectStatement>,
    artifact: Option<Uuid>,
) -> Result<Inventory, Error> {
    let artifacts = artifact_inputs(artifact)
        .and_where(Expr::col("location_id").is_in(locations.iter().copied()))
        .take();
    let selected = revisions.map_or_else(
        || Expr::val(false),
        |revisions| Expr::col(("r", "id")).in_subquery(revisions),
    );
    let query = revision_inputs(selected)
        .and_where(Expr::col(("p", "location_id")).is_in(locations.iter().copied()))
        .union(UnionType::All, artifacts)
        .take();
    let rows = query_tx!(tx, query, query_as_with, fetch);
    Inventory::read(rows).await
}

fn artifact_inputs(artifact: Option<Uuid>) -> SelectStatement {
    Query::select()
        .columns(["original", "manifest", "manifest_sha256"])
        .expr_as(Expr::val(false), "in_branch")
        .expr_as(matches_id(Expr::col("id"), artifact), "selected")
        .from("project_artifacts")
        .and_where(Expr::col("location_id").is_not_null())
        .take()
}

fn revision_inputs(selected: Expr) -> SelectStatement {
    // Keep broken parent links visible to a full installation inventory.
    Query::select()
        .columns([
            ("r", "original"),
            ("r", "manifest"),
            ("r", "manifest_sha256"),
        ])
        .expr_as(Expr::val(false), "in_branch")
        .expr_as(selected, "selected")
        .from_as("project_file_revisions", "r")
        .join_as(
            JoinType::LeftJoin,
            "project_files",
            "f",
            Expr::col(("r", "file_id")).equals(("f", "id")),
        )
        .join_as(
            JoinType::LeftJoin,
            "projects",
            "p",
            Expr::col(("f", "project_id")).equals(("p", "id")),
        )
        .take()
}

/// The blobs that no revision or upload at these locations uses. The caller must
/// have shut out writers there. One unreadable record keeps everything.
pub(super) async fn unreferenced(
    tx: &mut Transaction<'_>,
    locations: &[Uuid],
    mut blobs: BTreeSet<BlobKey>,
) -> Result<BTreeSet<BlobKey>, ApiError> {
    let used = inventory_at(tx, locations, None, None).await?;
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
    let mut tx = state.pool.read().await?;
    let (location_id, generation) = usage_selection(&mut tx, profile.0, &selection).await?;
    let inventory = branch_inventory(&mut tx, &selection).await?;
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

async fn usage_selection(
    tx: &mut Transaction<'_>,
    profile: Uuid,
    selection: &Selection,
) -> Result<(Uuid, i64), Error> {
    let mut query = Query::select();
    query
        .columns([("p", "location_id"), ("p", "working_generation")])
        .from_as("projects", "p")
        .join_as(
            JoinType::InnerJoin,
            "project_members",
            "m",
            Expr::col(("m", "project_id")).equals(("p", "id")),
        )
        .and_where(Expr::col(("p", "id")).eq(selection.id))
        .and_where(Expr::col(("m", "profile_id")).eq(profile));
    if let Some(revision) = selection.revision {
        let selected = Query::select()
            .expr(Expr::val(1))
            .from_as("project_file_revisions", "r")
            .join_as(
                JoinType::InnerJoin,
                "project_files",
                "f",
                Expr::col(("f", "id")).equals(("r", "file_id")),
            )
            .and_where(Expr::col(("r", "id")).eq(revision))
            .and_where(Expr::col(("f", "project_id")).equals(("p", "id")))
            .take();
        query.and_where(Expr::exists(selected));
    }
    query_tx!(tx, query, query_as_with, fetch_optional)?.ok_or(Error::NotFound)
}

async fn branch_inventory(
    tx: &mut Transaction<'_>,
    selection: &Selection,
) -> Result<Inventory, Error> {
    let query = Query::select()
        .columns([
            ("r", "original"),
            ("r", "manifest"),
            ("r", "manifest_sha256"),
        ])
        .expr_as(Expr::col(("branch", "id")).is_not_null(), "in_branch")
        .expr_as(
            matches_id(Expr::col(("r", "id")), selection.revision),
            "selected",
        )
        .from_as("project_files", "f")
        .join_as(
            JoinType::InnerJoin,
            "project_file_revisions",
            "r",
            Expr::col(("r", "file_id")).equals(("f", "id")),
        )
        .left_join("branch", Expr::col(("branch", "id")).equals(("r", "id")))
        .and_where(Expr::col(("f", "project_id")).eq(selection.id))
        .with_cte(edit_parents(selection.revision))
        .take();
    let rows = query_tx!(tx, query, query_as_with, fetch);
    Inventory::read(rows).await
}

fn edit_parents(revision: Option<Uuid>) -> WithClause {
    // Input and snapshot links protect saves but don't add copies of their bytes.
    let parents = Query::select()
        .column(("r", "parent_revision_id"))
        .from("branch")
        .join_as(
            JoinType::InnerJoin,
            "project_file_revisions",
            "r",
            Expr::col(("r", "id")).equals(("branch", "id")),
        )
        .and_where(Expr::col(("r", "parent_revision_id")).is_not_null())
        .take();
    let branch = Query::select()
        .expr(revision)
        .and_where(Expr::val(revision).is_not_null())
        .union(UnionType::Distinct, parents)
        .take();
    WithClause::new()
        .recursive(true)
        .cte(
            CommonTableExpression::new()
                .table_name("branch")
                .column("id")
                .query(branch)
                .to_owned(),
        )
        .to_owned()
}
