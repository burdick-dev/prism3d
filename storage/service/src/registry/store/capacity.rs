use prism3d_contracts::storage::objects_v1::{LocationId, StorageError};
use prism3d_contracts::storage::warnings_v1::Threshold;
use sea_query::{Expr, ExprTrait, Query};
use uuid::Uuid;

use super::{LOCATIONS, PostgresQueryBuilder, SqliteQueryBuilder, SqlxBinder, Store};
use crate::registry::writes::uncertain;
use crate::registry::{AdminError, LocationRevision, RegistryError};

const BUDGET: &str = "storage_write_budget";

#[derive(Default, sqlx::FromRow)]
pub(in crate::registry) struct Limits {
    quota_bytes: Option<i64>,
    warning_bytes: Option<i64>,
    warning_percent: Option<i64>,
}

impl Limits {
    pub(in crate::registry) fn new(
        quota: Option<u64>,
        threshold: Threshold,
    ) -> Result<Self, AdminError> {
        let Ok(quota_bytes) = quota.map(i64::try_from).transpose() else {
            return Err(AdminError::InvalidLimit);
        };
        let (warning_bytes, warning_percent) = match threshold {
            Threshold::Off => (None, None),
            Threshold::RemainingBytes(value) => {
                let Ok(bytes) = i64::try_from(value) else {
                    return Err(AdminError::InvalidLimit);
                };
                (Some(bytes), None)
            }
            Threshold::RemainingPercent(value) => (None, Some(i64::from(value))),
        };
        Ok(Self {
            quota_bytes,
            warning_bytes,
            warning_percent,
        })
    }

    pub(in crate::registry) fn quota(&self) -> Result<Option<u64>, StorageError> {
        self.quota_bytes
            .map(u64::try_from)
            .transpose()
            .map_err(uncertain)
    }

    pub(in crate::registry) fn threshold(&self) -> Result<Threshold, StorageError> {
        match (self.warning_bytes, self.warning_percent) {
            (None, None) => Ok(Threshold::Off),
            (Some(bytes), None) => Ok(Threshold::RemainingBytes(
                u64::try_from(bytes).map_err(uncertain)?,
            )),
            (None, Some(percent @ 1..=100)) => Ok(Threshold::RemainingPercent(
                u8::try_from(percent).map_err(uncertain)?,
            )),
            _ => Err(StorageError::Uncertain),
        }
    }
}

#[derive(sqlx::FromRow)]
pub(in crate::registry) struct Usage {
    pub id: Uuid,
    pub location_revision: Uuid,
    pub root_key: String,
    pub marker: Uuid,
    pub charged_bytes: i64,
    pub pending_bytes: i64,
    pub admission_revision: i64,
}

impl Store {
    pub(in crate::registry) async fn save_limits(
        &self,
        id: LocationId,
        previous: LocationRevision,
        limits: Limits,
    ) -> Result<LocationRevision, RegistryError> {
        let revision = LocationRevision(Uuid::new_v4());
        let mut update = Query::update();
        update
            .table(LOCATIONS)
            .value("quota_bytes", limits.quota_bytes)
            .value("warning_bytes", limits.warning_bytes)
            .value("warning_percent", limits.warning_percent)
            .value("revision", revision.0)
            .and_where(Expr::col("id").eq(Uuid::from(id)))
            .and_where(Expr::col("revision").eq(previous.0))
            .and_where(
                Expr::col("bucket_binding")
                    .is_null()
                    .or(Expr::col("bucket_ready").eq(true)),
            );
        with_pool!(self, update, |pool, sql, args| {
            if sqlx::query_with(sql, args)
                .execute(pool)
                .await?
                .rows_affected()
                != 1
            {
                return Err(RegistryError::Conflict);
            }
            Ok(revision)
        })
    }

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
            .expr_as(Expr::col((LOCATIONS, "revision")), "location_revision")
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
        // Serialize both local and bucket charges with quota edits on this row.
        // Subtract before comparing so an oversized request cannot overflow.
        .and_where(
            Expr::col("quota_bytes")
                .is_null()
                .or(Expr::col("charged_bytes").lte(Expr::col("quota_bytes").sub(charge))),
        )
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
