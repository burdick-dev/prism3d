use prism3d_contracts::storage::objects_v1::{LocationId, StorageError};
use sea_query::{Expr, ExprTrait, Query};
use uuid::Uuid;

use super::{LOCATIONS, PostgresQueryBuilder, SqliteQueryBuilder, SqlxBinder, Store};
use crate::registry::writes::uncertain;

const BUDGET: &str = "storage_write_budget";

#[derive(sqlx::FromRow)]
pub(in crate::registry) struct Usage {
    pub id: Uuid,
    pub root_key: String,
    pub marker: Uuid,
    pub charged_bytes: i64,
    pub pending_bytes: i64,
    pub admission_revision: i64,
}

impl Store {
    /// Read the target and every outstanding local allocation in one snapshot.
    /// Completed stages can only reduce pending demand. New local reservations
    /// invalidate the snapshot before their own charge becomes visible.
    pub(in crate::registry) async fn usage(
        &self,
        id: LocationId,
        include_peers: bool,
    ) -> Result<Vec<Usage>, StorageError> {
        let mut selected = Expr::col("id").eq(Uuid::from(id));
        if include_peers {
            selected = selected.or(Expr::col("bucket_binding")
                .is_null()
                .and(Expr::col("pending_bytes").gt(0_i64)));
        }
        let mut query = Query::select();
        query
            .columns(["id", "root_key", "marker", "charged_bytes", "pending_bytes"])
            .expr_as(Expr::col((BUDGET, "revision")), "admission_revision")
            .from(LOCATIONS)
            .from(BUDGET)
            .and_where(selected);
        with_pool!(self, query, |pool, sql, args| {
            sqlx::query_as_with(sql, args)
                .fetch_all(pool)
                .await
                .map_err(uncertain)
        })
    }
}

pub(super) fn advance(revision: i64) -> Result<sea_query::UpdateStatement, StorageError> {
    Ok(Query::update()
        .table(BUDGET)
        .value(
            "revision",
            revision.checked_add(1).ok_or(StorageError::Uncertain)?,
        )
        .and_where(Expr::col("revision").eq(revision))
        .take())
}

pub(super) fn debit(id: LocationId, charge: i64, limit: i64) -> sea_query::UpdateStatement {
    Query::update()
        .table(LOCATIONS)
        .value("charged_bytes", Expr::col("charged_bytes").add(charge))
        .value("pending_bytes", Expr::col("pending_bytes").add(charge))
        .and_where(Expr::col("id").eq(Uuid::from(id)))
        .and_where(
            Expr::col("bucket_binding")
                .is_null()
                .or(Expr::col("bucket_ready").eq(true)),
        )
        .and_where(Expr::col("charged_bytes").lte(limit - charge))
        .take()
}

pub(super) fn allocated(id: LocationId, charge: i64) -> sea_query::UpdateStatement {
    Query::update()
        .table(LOCATIONS)
        .value("pending_bytes", Expr::col("pending_bytes").sub(charge))
        .and_where(Expr::col("id").eq(Uuid::from(id)))
        .and_where(Expr::col("pending_bytes").gte(charge))
        .take()
}

/// A reservation with no candidate no longer needs either kind of charge.
pub(super) fn unused(id: LocationId, charge: i64) -> sea_query::UpdateStatement {
    allocated(id, charge)
        .value("charged_bytes", Expr::col("charged_bytes").sub(charge))
        .take()
}
