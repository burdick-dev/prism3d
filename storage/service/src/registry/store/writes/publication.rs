use prism3d_contracts::storage::objects_v1::{ObjectId, OwnerId, ReleaseId, StorageError};

use super::{Expr, ExprTrait, PostgresQueryBuilder, Query, SqliteQueryBuilder, SqlxBinder};
use super::{State, Store, Uuid, WRITES, Write, uncertain};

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
                .and(published()),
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
            .value("published", true)
            .and_where(exact(write))
            .and_where(Expr::col("published").eq(false))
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
            .and_where(published())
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
}

fn exact(write: &Write) -> Expr {
    Expr::col("owner_id")
        .eq(write.owner_id)
        .and(Expr::col("write_id").eq(write.write_id))
        .and(Expr::col("object_id").eq(write.object_id))
}

fn published() -> Expr {
    Expr::col("published").eq(true)
}
