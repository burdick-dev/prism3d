//! Referenced payloads, not disk space or a deletion plan. Projects store
//! originals and decoded package parts in the same per-location namespace.
mod removal;

use std::collections::{BTreeMap, BTreeSet};

use axum::Json;
use axum::extract::{Path, State, rejection::PathRejection};
use futures_util::{TryStreamExt, stream::BoxStream};
use sea_query::extension::postgres::PgExpr;
use sea_query::{
    CommonTableExpression, Expr, ExprTrait, JoinType, PostgresQueryBuilder, Query, UnionType,
    WithClause,
};
use sea_query_sqlx::SqlxBinder;
use serde::{Deserialize, Serialize};
use sqlx::{AssertSqlSafe, PgPool, PgTransaction, types::Json as DbJson};
use uuid::Uuid;

use super::{ApiError, Library, original::Original, store, store::snapshot};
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

/// Trusted Projects operation only. Includes every private artifact and every
/// project at this location. Never expose this calculation to a project member.
pub async fn location(pool: &PgPool, id: Uuid) -> Result<Totals, Error> {
    let mut tx = snapshot(pool).await?;
    let (sql, args) = Query::select()
        .column("id")
        .from("project_storage_locations")
        .and_where(Expr::col("id").eq(id))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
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
    let artifacts = Query::select()
        .columns(["original", "manifest", "manifest_sha256"])
        .expr(Expr::val(false))
        .expr(store::is_not_distinct_from(Expr::col("id"), artifact))
        .from("project_artifacts")
        .and_where(Expr::col("location_id").eq_any(locations.iter().copied()))
        .take();
    let (sql, args) = Query::select()
        .columns([
            ("r", "original"),
            ("r", "manifest"),
            ("r", "manifest_sha256"),
        ])
        .expr_as(Expr::val(false), "in_branch")
        .expr_as(
            Expr::col(("r", "id")).eq_any(revisions.iter().copied()),
            "selected",
        )
        .from_as("projects", "p")
        .join_as(
            JoinType::InnerJoin,
            "project_files",
            "f",
            Expr::col(("f", "project_id")).equals(("p", "id")),
        )
        .join_as(
            JoinType::InnerJoin,
            "project_file_revisions",
            "r",
            Expr::col(("r", "file_id")).equals(("f", "id")),
        )
        .and_where(Expr::col(("p", "location_id")).eq_any(locations.iter().copied()))
        .union(UnionType::All, artifacts)
        .build_sqlx(PostgresQueryBuilder);
    let rows = sqlx::query_as_with(AssertSqlSafe(sql), args).fetch(&mut **tx);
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
    tx: &mut PgTransaction<'_>,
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
    let (sql, args) = query.build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or(Error::NotFound)
}

async fn branch_inventory(
    tx: &mut PgTransaction<'_>,
    selection: &Selection,
) -> Result<Inventory, Error> {
    let (sql, args) = Query::select()
        .columns([
            ("r", "original"),
            ("r", "manifest"),
            ("r", "manifest_sha256"),
        ])
        .expr_as(Expr::col(("branch", "id")).is_not_null(), "in_branch")
        .expr_as(
            store::is_not_distinct_from(Expr::col(("r", "id")), selection.revision),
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
        .build_sqlx(PostgresQueryBuilder);
    let rows = sqlx::query_as_with(AssertSqlSafe(sql), args).fetch(&mut **tx);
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
