use prism3d_contracts::storage::objects_v1::StorageError;
use sea_query::{Expr, ExprTrait, Query, UpdateStatement};

use super::{Disposition, MIN_CHARGE, State, Store, WRITES, Write, exact, uncertain};
use super::{PostgresQueryBuilder, SqliteQueryBuilder, SqlxBinder};
use crate::registry::store::LOCATIONS;

#[derive(Clone, Copy, PartialEq, Eq, sqlx::Type)]
#[repr(i16)]
pub(in crate::registry) enum Reclaim {
    Retained = 0,
    Removing = 1,
    Removed = 2,
}

fn transition(write: &Write, from: Reclaim, to: Reclaim) -> UpdateStatement {
    Query::update()
        .table(WRITES)
        .value("reclaim", to as i16)
        .and_where(exact(write))
        .and_where(Disposition::Published.predicate())
        .and_where(Expr::col("state").eq(State::Verified as i16))
        .and_where(Expr::col("release_id").eq(write.release_id))
        .and_where(Expr::col("sha256").eq(write.sha256.clone()))
        .and_where(Expr::col("stamp").eq(write.stamp.clone()))
        .and_where(Expr::col("reclaim").eq(from as i16))
        .take()
}

impl Store {
    /// Only a locked, verified file can start removal. Recheck the exact
    /// release on resume too, without holding a SQL lock across filesystem I/O.
    pub(in crate::registry) async fn begin_removal(
        &self,
        write: &Write,
    ) -> Result<(), StorageError> {
        let mut update = transition(write, write.reclaim, Reclaim::Removing);
        update.and_where(super::transfer::protects(write).not());
        update.and_where(crate::registry::store::snapshots::unpinned(write.object_id));
        with_pool!(self, update, |pool, sql, args| {
            let row = sqlx::query_with(sql, args)
                .execute(pool)
                .await
                .map_err(uncertain)?;
            if row.rows_affected() != 1 {
                return Err(StorageError::Uncertain);
            }
            Ok(())
        })
    }

    /// Never lose the write or release receipt. Only the transaction that
    /// completes the removal credits quota; staging already cleared pending.
    pub(in crate::registry) async fn finish_removal(
        &self,
        write: &Write,
    ) -> Result<(), StorageError> {
        let update = transition(write, Reclaim::Removing, Reclaim::Removed);
        self.credit_removal(write, update).await
    }

    pub(super) async fn credit_removal(
        &self,
        write: &Write,
        update: UpdateStatement,
    ) -> Result<(), StorageError> {
        let charge = std::cmp::max(write.bytes, MIN_CHARGE);
        let credit = Query::update()
            .table(LOCATIONS)
            .value("charged_bytes", Expr::col("charged_bytes").sub(charge))
            .and_where(Expr::col("id").eq(write.location_id))
            .and_where(Expr::col("bucket_binding").is_null())
            .and_where(Expr::col("charged_bytes").gte(charge))
            .take();
        with_pool!(self, update, |pool, sql, args, builder| {
            let mut tx = pool.begin().await.map_err(uncertain)?;
            let row = sqlx::query_with(sql, args)
                .execute(&mut *tx)
                .await
                .map_err(uncertain)?;
            if row.rows_affected() != 1 {
                return Err(StorageError::Uncertain);
            }
            let (sql, args) = credit.build_sqlx(builder());
            let row = sqlx::query_with(sqlx::AssertSqlSafe(sql), args)
                .execute(&mut *tx)
                .await
                .map_err(uncertain)?;
            if row.rows_affected() != 1 {
                return Err(StorageError::Uncertain);
            }
            tx.commit().await.map_err(uncertain)
        })
    }
}
