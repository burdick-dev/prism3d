use futures_util::TryStreamExt;
use futures_util::stream::BoxStream;
use sea_query::{Expr, ExprTrait, JoinType, LockType, Order, Query, SelectStatement};
use sqlx::types::Json;
use uuid::Uuid;

use super::{ApiError, changed, store};
use crate::database::{Engine, Transaction, expressions, query_tx};
use crate::library::original::Original;
use crate::three_mf::Manifest;

#[derive(PartialEq, serde::Serialize, sqlx::FromRow)]
pub(super) struct Key {
    id: Uuid,
    file_id: Uuid,
    manifest_sha256: Option<Vec<u8>>,
    pub(super) original: Option<Json<Original>>,
}

/// Manual moves take the whole history at copy time. A scheduled move
/// must never copy an extra revision added after its approved preview.
#[derive(Clone, Copy)]
pub(super) struct History<'a> {
    pub(super) project: Uuid,
    pub(super) approved: Option<&'a [Key]>,
}

impl History<'_> {
    pub(super) fn check(self, position: usize, revision: &Key) -> Result<(), ApiError> {
        if self
            .approved
            .is_some_and(|keys| keys.get(position) != Some(revision))
        {
            return Err(changed());
        }
        Ok(())
    }
}

#[derive(sqlx::FromRow)]
pub(super) struct Revision {
    #[sqlx(flatten)]
    key: Key,
    manifest: Option<Json<Manifest>>,
}

impl Revision {
    pub(super) fn checked(self) -> Result<(Key, Option<Manifest>), ApiError> {
        let manifest = self.manifest.map(|value| value.0);
        store::verify_manifest(manifest.as_ref(), self.key.manifest_sha256.as_deref())?;
        Ok((self.key, manifest))
    }
}

pub(super) fn revisions<'a>(
    tx: &'a mut Transaction<'_>,
    project: Uuid,
    lock: bool,
) -> BoxStream<'a, Result<Revision, sqlx::Error>> {
    let query = revision_query(tx.engine(), project, lock);
    query_tx!(tx, query, query_as_with, fetch)
}

pub(super) fn revision_query(engine: Engine, project: Uuid, lock: bool) -> SelectStatement {
    let mut query = Query::select();
    query
        .columns([
            ("r", "id"),
            ("r", "file_id"),
            ("r", "manifest_sha256"),
            ("r", "manifest"),
            ("r", "original"),
        ])
        .from_as("project_files", "f")
        .join_as(
            JoinType::InnerJoin,
            "project_file_revisions",
            "r",
            Expr::col(("r", "file_id")).equals(("f", "id")),
        )
        .and_where(Expr::col(("f", "project_id")).eq(project))
        .order_by(("r", "id"), Order::Asc);
    if lock && engine == Engine::Postgres {
        query.lock_with_tables(LockType::Update, ["r"]);
    }
    query
}

pub(super) async fn switch(
    tx: &mut Transaction<'_>,
    project: Uuid,
    destination: Uuid,
    copied: &[Key],
) -> Result<(), ApiError> {
    // The project and writer are already locked. Lock each FK parent before
    // reading its children in a fresh statement, so even inserts that were
    // in flight when the lock was taken are visible to the comparison.
    if tx.engine() == Engine::Postgres {
        let query = Query::select()
            .column("id")
            .from("project_files")
            .and_where(Expr::col("project_id").eq(project))
            .order_by("id", Order::Asc)
            .lock(LockType::Update)
            .take();
        query_tx!(tx, query, query_with, execute)?;
    }
    verify_history(tx, project, copied).await?;
    let query = Query::update()
        .table("projects")
        .value("location_id", destination)
        .value("location_revision", expressions::uuid(tx.engine()))
        .and_where(Expr::col("id").eq(project))
        .take();
    if query_tx!(tx, query, query_with, execute)?.rows_affected() != 1 {
        return Err(changed());
    }
    Ok(())
}

async fn verify_history(
    tx: &mut Transaction<'_>,
    project: Uuid,
    copied: &[Key],
) -> Result<(), ApiError> {
    let mut current = revisions(tx, project, true);
    for expected in copied {
        let revision = current.try_next().await?.ok_or_else(changed)?;
        let (key, _) = revision.checked().map_err(|_mismatch| changed())?;
        if key != *expected {
            return Err(changed());
        }
    }
    if current.try_next().await?.is_some() {
        return Err(changed());
    }
    Ok(())
}
