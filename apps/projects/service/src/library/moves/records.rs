use futures_util::TryStreamExt;
use futures_util::stream::BoxStream;
use sea_query::{Expr, ExprTrait, Func, JoinType, LockType, Order, PostgresQueryBuilder, Query};
use sea_query_sqlx::SqlxBinder;
use sqlx::types::Json;
use sqlx::{AssertSqlSafe, PgTransaction};
use uuid::Uuid;

use super::{ApiError, changed, store};
use crate::library::original::Original;
use crate::three_mf::Manifest;

#[derive(PartialEq, sqlx::FromRow)]
pub(super) struct Key {
    id: Uuid,
    file_id: Uuid,
    manifest_sha256: Option<Vec<u8>>,
    pub(super) original: Option<Json<Original>>,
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
    tx: &'a mut PgTransaction<'_>,
    project: Uuid,
    lock: bool,
) -> BoxStream<'a, Result<Revision, sqlx::Error>> {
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
    if lock {
        query.lock_with_tables(LockType::Update, ["r"]);
    }
    let (sql, args) = query.build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args).fetch(&mut **tx)
}

pub(super) async fn switch(
    tx: &mut PgTransaction<'_>,
    project: Uuid,
    destination: Uuid,
    copied: &[Key],
) -> Result<(), ApiError> {
    // The project and writer are already locked. Lock each FK parent before
    // reading its children in a fresh statement, so even inserts that were
    // in flight when the lock was taken are visible to the comparison.
    let (sql, args) = Query::select()
        .column("id")
        .from("project_files")
        .and_where(Expr::col("project_id").eq(project))
        .order_by("id", Order::Asc)
        .lock(LockType::Update)
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut **tx)
        .await?;
    verify_history(tx, project, copied).await?;
    let (sql, args) = Query::update()
        .table("projects")
        .value("location_id", destination)
        .value("location_revision", Func::cust("gen_random_uuid"))
        .and_where(Expr::col("id").eq(project))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

async fn verify_history(
    tx: &mut PgTransaction<'_>,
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
