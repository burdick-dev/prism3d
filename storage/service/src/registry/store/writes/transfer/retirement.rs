use sea_query::UpdateStatement;

use super::{
    Disposition, Expr, ExprTrait, PostgresQueryBuilder, Query, Reclaim, SqliteQueryBuilder,
    SqlxBinder, State, StorageError, Store, TRANSFERS, Transfer, TransferRequest, Uuid, WRITES,
    Write, matches_intent, uncertain, verified,
};
use crate::registry::TierRetirement;

impl Transfer {
    fn check_placement(&self) -> Result<(), StorageError> {
        if !self.switched() {
            return Err(StorageError::Conflict);
        }
        if self.source.reclaim != Reclaim::Retained
            || self.copy.disposition != Disposition::Pending
            || self.copy.state != State::Verified
        {
            return Err(StorageError::Uncertain);
        }
        Ok(())
    }

    pub(in crate::registry) fn retiring(
        &self,
        part: TierRetirement,
    ) -> Result<(&Write, Reclaim), StorageError> {
        self.check_placement()?;
        match part {
            TierRetirement::Source => Ok((&self.source, self.source_reclaim)),
            TierRetirement::Backing(id) => {
                if self.source.release_id != Some(id.into())
                    || self.source_reclaim != Reclaim::Removed
                {
                    return Err(StorageError::Conflict);
                }
                Ok((&self.copy, self.backing_reclaim))
            }
        }
    }

    // A policy may change after a switch. The immutable transfer, both
    // writes, authoritative binding and any required release may not.
    fn transition(
        &self,
        request: TransferRequest,
        part: TierRetirement,
        next: Reclaim,
    ) -> Result<UpdateStatement, StorageError> {
        let mut source = Query::select();
        source
            .column("object_id")
            .from(WRITES)
            .and_where(verified(&self.source))
            .and_where(Disposition::Published.predicate())
            .and_where(Expr::col("backing_object_id").eq(self.copy.object_id))
            .and_where(Expr::col("reclaim").eq(Reclaim::Retained as i16));
        let column = match part {
            TierRetirement::Source => "source_reclaim",
            TierRetirement::Backing(id) => {
                source.and_where(Expr::col("release_id").eq(Uuid::from(id)));
                "backing_reclaim"
            }
        };
        let backing = Query::select()
            .column("object_id")
            .from(WRITES)
            .and_where(verified(&self.copy))
            .and_where(Disposition::Pending.predicate())
            .take();
        Ok(Query::update()
            .table(TRANSFERS)
            .value(column, next as i16)
            .and_where(matches_intent(self.source.owner_id.into(), request)?)
            .and_where(Expr::col("source_location_id").eq(self.source.location_id))
            .and_where(Expr::col("source_reclaim").eq(self.source_reclaim as i16))
            .and_where(Expr::col("backing_reclaim").eq(self.backing_reclaim as i16))
            .and_where(Expr::exists(source))
            .and_where(Expr::exists(backing))
            .take())
    }
}

impl Store {
    pub(in crate::registry) async fn begin_retirement(
        &self,
        transfer: &mut Transfer,
        request: TransferRequest,
        part: TierRetirement,
    ) -> Result<(), StorageError> {
        let mut update = transfer.transition(request, part, Reclaim::Removing)?;
        let (write, _) = transfer.retiring(part)?;
        update.and_where(crate::registry::store::snapshots::unpinned(write.object_id));
        with_pool!(self, update, |pool, sql, args| {
            let result = sqlx::query_with(sql, args)
                .execute(pool)
                .await
                .map_err(uncertain)?;
            if result.rows_affected() != 1 {
                return Err(StorageError::Uncertain);
            }
        });
        match part {
            TierRetirement::Source => transfer.source_reclaim = Reclaim::Removing,
            TierRetirement::Backing(_) => transfer.backing_reclaim = Reclaim::Removing,
        }
        Ok(())
    }

    pub(in crate::registry) async fn finish_retirement(
        &self,
        transfer: &Transfer,
        request: TransferRequest,
        part: TierRetirement,
    ) -> Result<(), StorageError> {
        let update = transfer.transition(request, part, Reclaim::Removed)?;
        self.credit_removal(transfer.retiring(part)?.0, update)
            .await
    }
}
