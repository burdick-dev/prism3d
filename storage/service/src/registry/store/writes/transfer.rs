use prism3d_contracts::storage::objects_v1::{LocationId, OwnerId, StorageError};
use sea_query::{Func, InsertStatement, LockType, SelectStatement};

use super::{
    Disposition, Expr, ExprTrait, OnConflict, Query, Reclaim, State, Store, Uuid, WRITES, Write,
    exact, uncertain,
};
use super::{PostgresQueryBuilder, SqliteQueryBuilder, SqlxBinder, TransferRequest};
use crate::registry::store::policies;

mod retirement;

const TRANSFERS: &str = "storage_transfers";

pub(super) fn is_candidate() -> Expr {
    Expr::exists(
        Query::select()
            .column("write_id")
            .from(TRANSFERS)
            .and_where(Expr::col((TRANSFERS, "owner_id")).equals((WRITES, "owner_id")))
            .and_where(Expr::col((TRANSFERS, "write_id")).equals((WRITES, "write_id")))
            .take(),
    )
}

pub(super) fn protects(write: &Write) -> Expr {
    Expr::exists(
        Query::select()
            .column("write_id")
            .from(TRANSFERS)
            .and_where(Expr::col("source_object_id").eq(write.object_id))
            .take(),
    )
}

// Already inside the destination reservation transaction. Serialize with
// source release on PostgreSQL; SQLite already holds its writer lock.
pub(super) fn journal(
    owner: OwnerId,
    copy: TransferRequest,
    source: LocationId,
    bytes: i64,
) -> Result<InsertStatement, StorageError> {
    let assignment = copy.assignment;
    let selected = Query::select()
        .exprs([
            Expr::val(Uuid::from(owner)),
            Expr::val(Uuid::from(copy.id)),
            Expr::col("object_id"),
            Expr::col("location_id"),
            Expr::val(assignment.subject.0),
            Expr::val(assignment.revision),
            Expr::val(assignment.policy.id),
            Expr::val(assignment.policy.revision),
            Expr::val(copy.finalized_ns()?),
        ])
        .from(WRITES)
        .and_where(Expr::col("owner_id").eq(Uuid::from(owner)))
        .and_where(Expr::col("object_id").eq(Uuid::from(copy.reference.object)))
        .and_where(Expr::col("location_id").eq(Uuid::from(source)))
        .and_where(Expr::col("bytes").eq(bytes))
        .and_where(Expr::col("sha256").eq(copy.reference.content.sha256.to_vec()))
        .and_where(Disposition::Published.predicate())
        .and_where(Expr::col("release_id").is_null())
        .and_where(Expr::exists(policies::accepted(owner, assignment)))
        .lock(LockType::Update)
        .take();
    Ok(Query::insert()
        .into_table(TRANSFERS)
        .columns([
            "owner_id",
            "write_id",
            "source_object_id",
            "source_location_id",
            "subject_id",
            "assignment_revision",
            "policy_id",
            "policy_revision",
            "finalized_ns",
        ])
        .select_from(selected)
        .expect("every transfer field comes from the bound source and assignment")
        .on_conflict(
            OnConflict::column("source_object_id")
                .do_nothing()
                .to_owned(),
        )
        .take())
}

fn matches_intent(owner: OwnerId, copy: TransferRequest) -> Result<Expr, StorageError> {
    let assignment = copy.assignment;
    Ok(Expr::col("owner_id")
        .eq(Uuid::from(owner))
        .and(Expr::col("write_id").eq(Uuid::from(copy.id)))
        .and(Expr::col("source_object_id").eq(Uuid::from(copy.reference.object)))
        .and(Expr::col("subject_id").eq(assignment.subject.0))
        .and(Expr::col("assignment_revision").eq(assignment.revision))
        .and(Expr::col("policy_id").eq(assignment.policy.id))
        .and(Expr::col("policy_revision").eq(assignment.policy.revision))
        .and(Expr::col("finalized_ns").eq(copy.finalized_ns()?)))
}

fn intent(owner: OwnerId, copy: TransferRequest) -> Result<SelectStatement, StorageError> {
    Ok(Query::select()
        .column("source_location_id")
        .from(TRANSFERS)
        .and_where(matches_intent(owner, copy)?)
        .take())
}

fn verified(write: &Write) -> Expr {
    exact(write)
        .and(Expr::col("state").eq(State::Verified as i16))
        .and(Expr::col("sha256").eq(write.sha256.clone()))
        .and(Expr::col("stamp").eq(write.stamp.clone()))
}

#[derive(PartialEq, Eq)]
pub(in crate::registry) struct Transfer {
    pub source: Write,
    pub copy: Write,
    source_reclaim: Reclaim,
    backing_reclaim: Reclaim,
}

impl Transfer {
    pub fn switched(&self) -> bool {
        self.source.backing_object_id == Some(self.copy.object_id)
    }
}

impl Store {
    /// Aggregate live single-object transfers on the authoritative publication,
    /// not the candidate's verification status. No object IDs leave the store.
    pub(in crate::registry) async fn transfer_totals(&self) -> Result<(i64, i64), StorageError> {
        let query = Query::select()
            .expr(Func::count(Expr::col("source_object_id")))
            .expr(Func::count(Expr::col("backing_object_id")))
            .from(TRANSFERS)
            .inner_join(
                WRITES,
                Expr::col("source_object_id").equals((WRITES, "object_id")),
            )
            .and_where(Disposition::Published.predicate())
            .and_where(Expr::col("release_id").is_null())
            .take();
        with_pool!(self, query, |pool, sql, args| {
            sqlx::query_as_with(sql, args)
                .fetch_one(pool)
                .await
                .map_err(uncertain)
        })
    }

    pub(in crate::registry) async fn transfer(
        &self,
        owner: OwnerId,
        copy: TransferRequest,
    ) -> Result<Option<Transfer>, StorageError> {
        let id = Uuid::from(copy.id);
        let Some(write) = self.find_write(owner, Expr::col("write_id").eq(id)).await? else {
            return Ok(None);
        };
        if !write.is_transfer || write.reference()?.content != copy.reference.content {
            return Err(StorageError::Conflict);
        }
        let mut query = intent(owner, copy)?;
        query.columns(["source_reclaim", "backing_reclaim"]);
        with_pool!(self, query, |pool, sql, args| {
            let (location, source_reclaim, backing_reclaim): (Uuid, Reclaim, Reclaim) =
                sqlx::query_as_with(sql, args)
                    .fetch_optional(pool)
                    .await
                    .map_err(uncertain)?
                    .ok_or(StorageError::Conflict)?;
            let source = self
                .publication(owner, copy.reference.object)
                .await?
                .ok_or(StorageError::Uncertain)?;
            if source.location_id != location || source.reference()? != copy.reference {
                return Err(StorageError::Uncertain);
            }
            Ok(Some(Transfer {
                source,
                copy: write,
                source_reclaim,
                backing_reclaim,
            }))
        })
    }

    /// One statement orders the switch against release and concurrent switches.
    /// PostgreSQL locks the accepted policy and assignment through the update;
    /// SQLite serializes writers. No database lock spans backend I/O.
    pub(in crate::registry) async fn switch(
        &self,
        owner: OwnerId,
        request: TransferRequest,
        transfer: &Transfer,
    ) -> Result<bool, StorageError> {
        let Transfer { source, copy, .. } = transfer;
        let mut policy = policies::accepted(owner, request.assignment);
        policy
            .and_where(Expr::col("initial_id").eq(source.location_id))
            .and_where(Expr::col("destination_id").eq(copy.location_id));
        let candidate = Query::select()
            .column("object_id")
            .from(WRITES)
            .and_where(verified(copy))
            .and_where(Expr::col("release_id").is_null())
            .and_where(Disposition::Pending.predicate())
            .lock(LockType::Share)
            .take();
        let mut update = Query::update();
        update
            .table(WRITES)
            .value("backing_object_id", copy.object_id)
            .and_where(verified(source))
            .and_where(Expr::col("release_id").is_null())
            .and_where(Disposition::Published.predicate())
            .and_where(Expr::col("backing_object_id").is_null())
            .and_where(Expr::col("location_id").in_subquery(intent(owner, request)?))
            .and_where(Expr::exists(policy))
            .and_where(Expr::exists(candidate));
        with_pool!(self, update, |pool, sql, args| {
            sqlx::query_with(sql, args)
                .execute(pool)
                .await
                .map(|row| row.rows_affected() == 1)
                .map_err(uncertain)
        })
    }

    /// Follow only the private write journaled for this publication, never
    /// another owner's object or a fallback to the retained original.
    pub(in crate::registry) async fn backing(&self, source: Write) -> Result<Write, StorageError> {
        let Some(backing) = source.backing_object_id else {
            return Ok(source);
        };
        let selected = Query::select()
            .column("write_id")
            .from(TRANSFERS)
            .and_where(Expr::col("owner_id").eq(source.owner_id))
            .and_where(Expr::col("source_object_id").eq(source.object_id))
            .and_where(Expr::col("source_location_id").eq(source.location_id))
            .and_where(Expr::col("backing_reclaim").eq(Reclaim::Retained as i16))
            .take();
        let predicate = Expr::col("object_id")
            .eq(backing)
            .and(Expr::col("write_id").in_subquery(selected))
            .and(Expr::col("state").eq(State::Verified as i16))
            .and(Disposition::Pending.predicate())
            .and(Expr::col("bytes").eq(source.bytes))
            .and(Expr::col("sha256").eq(source.sha256));
        self.find_write(source.owner_id.into(), predicate)
            .await?
            .ok_or(StorageError::Uncertain)
    }
}
