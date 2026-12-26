use prism3d_contracts::storage::objects_v1::{
    Content, LocationId, ObjectId, ObjectRef, OwnerId, StorageError, WriteId, WriteRequest,
};
use sea_query::{Expr, ExprTrait, OnConflict, Query};
use sqlx::FromRow;
use uuid::Uuid;

use super::{PostgresQueryBuilder, SqliteQueryBuilder, SqlxBinder, Store, capacity};
use crate::registry::TransferRequest;
use crate::registry::capacity::{Budget, MIN_CHARGE};
use crate::registry::writes::uncertain;

mod publication;
mod reclaim;
mod transfer;
pub(in crate::registry) use reclaim::Reclaim;
pub(in crate::registry) use transfer::Transfer;

const WRITES: &str = "storage_writes";
const WRITE_COLUMNS: [&str; 8] = [
    "owner_id",
    "write_id",
    "object_id",
    "location_id",
    "bytes",
    "sha256",
    "state",
    "stamp",
];

#[derive(Clone, Copy, PartialEq, Eq, sqlx::Type)]
#[repr(i16)]
pub(in crate::registry) enum State {
    Reserved = 0,
    Staging = 1,
    Staged = 2,
    Verified = 3,
}

#[derive(Clone, Copy, PartialEq, Eq, sqlx::Type)]
#[repr(i16)]
pub(in crate::registry) enum Disposition {
    Pending = 0,
    Published = 1,
    Abandoned = 2,
}

pub(in crate::registry) enum Reservation {
    Accepted,
    Existing,
    Resample,
}

#[derive(FromRow, PartialEq, Eq)]
pub(in crate::registry) struct Write {
    owner_id: Uuid,
    write_id: Uuid,
    object_id: Uuid,
    backing_object_id: Option<Uuid>,
    location_id: Uuid,
    pub bytes: i64,
    pub sha256: Vec<u8>,
    pub state: State,
    pub stamp: Option<Vec<u8>>,
    pub disposition: Disposition,
    release_id: Option<Uuid>,
    pub reclaim: Reclaim,
    is_transfer: bool,
}

impl Write {
    pub fn id(&self) -> WriteId {
        self.write_id.into()
    }

    pub fn object(&self) -> ObjectId {
        self.object_id.into()
    }

    pub fn location(&self) -> LocationId {
        self.location_id.into()
    }

    pub fn reference(&self) -> Result<ObjectRef, StorageError> {
        Ok(ObjectRef {
            object: self.object(),
            content: Content {
                bytes: u64::try_from(self.bytes).map_err(uncertain)?,
                sha256: self.sha256.as_slice().try_into().map_err(uncertain)?,
            },
        })
    }

    pub fn is_live(&self) -> bool {
        self.disposition == Disposition::Published && self.release_id.is_none()
    }

    pub fn matches(&self, request: WriteRequest) -> bool {
        self.location() == request.location
            && u64::try_from(self.bytes) == Ok(request.content.bytes)
            && self.sha256 == request.content.sha256
    }
}

impl Store {
    pub(in crate::registry) async fn write(
        &self,
        owner: OwnerId,
        id: WriteId,
    ) -> Result<Option<Write>, StorageError> {
        let found = self
            .find_write(owner, Expr::col("write_id").eq(Uuid::from(id)))
            .await?;
        // Even an owner who knows the operation ID cannot supply arbitrary
        // bytes, abandon, or publish this private copy as a new object.
        if found.as_ref().is_some_and(|write| write.is_transfer) {
            return Err(StorageError::Conflict);
        }
        Ok(found)
    }

    async fn find_write(
        &self,
        owner: OwnerId,
        predicate: Expr,
    ) -> Result<Option<Write>, StorageError> {
        let mut select = Query::select();
        select
            .columns(WRITE_COLUMNS.into_iter().chain([
                "disposition",
                "release_id",
                "reclaim",
                "backing_object_id",
            ]))
            .expr_as(transfer::is_candidate(), "is_transfer")
            .from(WRITES)
            .and_where(Expr::col("owner_id").eq(Uuid::from(owner)))
            .and_where(predicate);
        with_pool!(self, select, |pool, sql, args| {
            sqlx::query_as_with(sql, args)
                .fetch_optional(pool)
                .await
                .map_err(uncertain)
        })
    }

    /// Guard the local capacity sample, charge the location and bind the ID
    /// in one transaction. Never charge an exact retry twice.
    pub(in crate::registry) async fn reserve(
        &self,
        owner: OwnerId,
        request: WriteRequest,
        bytes: i64,
        budget: Budget,
        transfer: Option<(TransferRequest, LocationId)>,
    ) -> Result<Reservation, StorageError> {
        let mut insert = Query::insert();
        insert
            .into_table(WRITES)
            .columns(WRITE_COLUMNS)
            .values_panic([
                Uuid::from(owner).into(),
                Uuid::from(request.id).into(),
                Uuid::new_v4().into(),
                Uuid::from(request.location).into(),
                bytes.into(),
                request.content.sha256.to_vec().into(),
                (State::Reserved as i16).into(),
                Option::<Vec<u8>>::None.into(),
            ])
            .on_conflict(
                OnConflict::columns(["owner_id", "write_id"])
                    .do_nothing()
                    .to_owned(),
            );
        let charge = std::cmp::max(bytes, MIN_CHARGE);
        let debit = capacity::debit(request.location, charge, budget.limit);

        with_pool!(self, insert, |pool, sql, args, builder| {
            let mut tx = pool.begin().await.map_err(uncertain)?;
            let row = sqlx::query_with(sql, args)
                .execute(&mut *tx)
                .await
                .map_err(uncertain)?;
            if row.rows_affected() == 0 {
                return Ok(Reservation::Existing);
            }
            if let Some(local) = budget.local {
                let (sql, args) = capacity::advance(local.revision)?.build_sqlx(builder());
                let updated = sqlx::query_with(sqlx::AssertSqlSafe(sql), args)
                    .execute(&mut *tx)
                    .await
                    .map_err(uncertain)?;
                if updated.rows_affected() == 0 {
                    return Ok(Reservation::Resample);
                }
                if charge > local.available {
                    return Err(StorageError::Capacity);
                }
            }
            let (sql, args) = debit.build_sqlx(builder());
            let budget = sqlx::query_with(sqlx::AssertSqlSafe(sql), args)
                .execute(&mut *tx)
                .await
                .map_err(uncertain)?;
            if budget.rows_affected() == 0 {
                return Err(StorageError::Capacity);
            }
            if let Some((copy, source)) = transfer {
                let journal = transfer::journal(owner, copy, source, bytes)?;
                let (sql, args) = journal.build_sqlx(builder());
                let row = sqlx::query_with(sqlx::AssertSqlSafe(sql), args)
                    .execute(&mut *tx)
                    .await
                    .map_err(uncertain)?;
                if row.rows_affected() != 1 {
                    return Err(StorageError::Conflict);
                }
            }
            tx.commit().await.map_err(uncertain)?;
            Ok(Reservation::Accepted)
        })
    }

    pub(in crate::registry) async fn claim_stage(
        &self,
        write: &Write,
    ) -> Result<bool, StorageError> {
        self.transition(write, &[State::Reserved], State::Staging)
            .await
    }

    pub(in crate::registry) async fn verify_stage(
        &self,
        write: &Write,
    ) -> Result<bool, StorageError> {
        self.transition(write, &[State::Staged, State::Verified], State::Verified)
            .await
    }

    // Claim and verification leave both the stamp and accounting unchanged.
    // Only settle() can finish a claim or abandon the write.
    async fn transition(
        &self,
        write: &Write,
        from: &[State],
        to: State,
    ) -> Result<bool, StorageError> {
        let mut update = Query::update();
        update
            .table(WRITES)
            .value("state", to as i16)
            .and_where(exact(write))
            .and_where(Disposition::Pending.predicate())
            .and_where(Expr::col("state").is_in(from.iter().map(|state| *state as i16)));
        if let Some(stamp) = &write.stamp {
            update.and_where(Expr::col("stamp").eq(stamp.clone()));
        }
        with_pool!(self, update, |pool, sql, args| {
            sqlx::query_with(sql, args)
                .execute(pool)
                .await
                .map(|row| row.rows_affected() == 1)
                .map_err(uncertain)
        })
    }

    /// Staging and abandonment can finish in either order. Only the update
    /// that first establishes both Abandoned and Reserved refunds the charge.
    /// Use the locked row, not the caller's earlier observation of the write.
    pub(in crate::registry) async fn settle(
        &self,
        write: &Write,
        decision: Decision<'_>,
    ) -> Result<bool, StorageError> {
        let mut update = Query::update();
        update.table(WRITES).and_where(exact(write));
        match decision {
            Decision::Abandon => {
                update
                    .value("disposition", Disposition::Abandoned as i16)
                    .and_where(Disposition::Pending.predicate());
            }
            Decision::Complete(stamp) => {
                // A late result still settles accounting, but can never
                // reverse an abandonment or grant publication authority.
                update
                    .value("state", State::Staged as i16)
                    .value("stamp", stamp.to_vec())
                    .and_where(Expr::col("state").eq(State::Staging as i16));
            }
            Decision::Discard => {
                update
                    .value("state", State::Reserved as i16)
                    .and_where(Expr::col("state").eq(State::Staging as i16));
            }
        }
        update.returning(Query::returning().columns(["state", "disposition"]));
        with_pool!(self, update, |pool, sql, args, builder| {
            let mut tx = pool.begin().await.map_err(uncertain)?;
            let row: Option<(State, Disposition)> = sqlx::query_as_with(sql, args)
                .fetch_optional(&mut *tx)
                .await
                .map_err(uncertain)?;
            let Some((state, disposition)) = row else {
                return Ok(false);
            };
            let charge = std::cmp::max(write.bytes, MIN_CHARGE);
            let adjustment = if state == State::Reserved && disposition == Disposition::Abandoned {
                Some(capacity::unused(write.location(), charge))
            } else if matches!(decision, Decision::Complete(_)) {
                Some(capacity::allocated(write.location(), charge))
            } else {
                None
            };
            if let Some(adjustment) = adjustment {
                let (sql, args) = adjustment.build_sqlx(builder());
                let updated = sqlx::query_with(sqlx::AssertSqlSafe(sql), args)
                    .execute(&mut *tx)
                    .await
                    .map_err(uncertain)?;
                if updated.rows_affected() != 1 {
                    return Err(StorageError::Uncertain);
                }
            }
            tx.commit().await.map_err(uncertain)?;
            Ok(matches!(decision, Decision::Abandon) || disposition == Disposition::Pending)
        })
    }
}

pub(in crate::registry) enum Decision<'a> {
    Abandon,
    Complete(&'a [u8; 32]),
    Discard,
}

fn exact(write: &Write) -> Expr {
    Expr::col("owner_id")
        .eq(write.owner_id)
        .and(Expr::col("write_id").eq(write.write_id))
        .and(Expr::col("object_id").eq(write.object_id))
        .and(Expr::col("location_id").eq(write.location_id))
        .and(Expr::col("bytes").eq(write.bytes))
}

impl Disposition {
    fn predicate(self) -> Expr {
        Expr::col("disposition").eq(self as i16)
    }
}
