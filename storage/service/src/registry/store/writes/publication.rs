use prism3d_contracts::storage::objects_v1::{ObjectId, OwnerId, ReleaseId, StorageError};

use super::{Disposition, State, Store, Uuid, WRITES, Write, uncertain};
use super::{Expr, ExprTrait, PostgresQueryBuilder, Query, SqliteQueryBuilder, SqlxBinder};

impl Store {
    pub(in crate::registry) async fn publication(
        &self,
        owner: OwnerId,
        object: ObjectId,
    ) -> Result<Option<Write>, StorageError> {
        self.find_write(
            owner,
            Expr::col("object_id")
                .eq(Uuid::from(object))
                .and(Disposition::Published.predicate()),
        )
        .await
    }

    pub(in crate::registry) async fn release_receipt(
        &self,
        owner: OwnerId,
        id: ReleaseId,
    ) -> Result<Option<Write>, StorageError> {
        self.find_write(owner, Expr::col("release_id").eq(Uuid::from(id)))
            .await
    }

    pub(in crate::registry) async fn publish(&self, write: &Write) -> Result<bool, StorageError> {
        let mut update = Query::update();
        update
            .table(WRITES)
            .value("disposition", Disposition::Published as i16)
            .and_where(exact(write))
            .and_where(Disposition::Pending.predicate())
            .and_where(Expr::col("state").eq(State::Verified as i16))
            .and_where(Expr::col("stamp").eq(write.stamp.clone()));
        with_pool!(self, update, |pool, sql, args| {
            sqlx::query_with(sql, args)
                .execute(pool)
                .await
                .map(|row| row.rows_affected() == 1)
                .map_err(uncertain)
        })
    }

    pub(in crate::registry) async fn release(
        &self,
        write: &Write,
        id: ReleaseId,
    ) -> Result<bool, StorageError> {
        let mut update = Query::update();
        update
            .table(WRITES)
            .value("release_id", Uuid::from(id))
            .and_where(exact(write))
            .and_where(Disposition::Published.predicate())
            .and_where(Expr::col("release_id").is_null());
        with_pool!(self, update, |pool, sql, args| {
            match sqlx::query_with(sql, args).execute(pool).await {
                Ok(row) => Ok(row.rows_affected() == 1),
                Err(error)
                    if error
                        .as_database_error()
                        .is_some_and(|e| e.is_unique_violation()) =>
                {
                    Err(StorageError::Conflict)
                }
                Err(error) => Err(uncertain(error)),
            }
        })
    }

    pub(in crate::registry) async fn abandon(&self, write: &Write) -> Result<bool, StorageError> {
        let mut update = Query::update();
        update
            .table(WRITES)
            .value("disposition", Disposition::Abandoned as i16)
            .and_where(exact(write))
            .and_where(Disposition::Pending.predicate());
        with_pool!(self, update, |pool, sql, args| {
            sqlx::query_with(sql, args)
                .execute(pool)
                .await
                .map(|row| row.rows_affected() == 1)
                .map_err(uncertain)
        })
    }
}

fn exact(write: &Write) -> Expr {
    Expr::col("owner_id")
        .eq(write.owner_id)
        .and(Expr::col("write_id").eq(write.write_id))
        .and(Expr::col("object_id").eq(write.object_id))
}
