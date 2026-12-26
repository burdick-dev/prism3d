use prism3d_contracts::storage::objects_v1::{LocationId, OwnerId, StorageError};
use sea_query::{InsertStatement, LockType};

use super::{
    Disposition, Expr, ExprTrait, OnConflict, Query, Store, Uuid, WRITES, Write, uncertain,
};
use super::{PostgresQueryBuilder, SqliteQueryBuilder, SqlxBinder, TransferRequest};
use crate::registry::store::policies;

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

impl Store {
    pub(in crate::registry) async fn transfer(
        &self,
        owner: OwnerId,
        copy: TransferRequest,
    ) -> Result<Option<(Write, LocationId)>, StorageError> {
        let id = Uuid::from(copy.id);
        let Some(write) = self.find_write(owner, Expr::col("write_id").eq(id)).await? else {
            return Ok(None);
        };
        if !write.is_transfer || write.reference()?.content != copy.reference.content {
            return Err(StorageError::Conflict);
        }
        let assignment = copy.assignment;
        let query = Query::select()
            .column("source_location_id")
            .from(TRANSFERS)
            .and_where(Expr::col("owner_id").eq(Uuid::from(owner)))
            .and_where(Expr::col("write_id").eq(id))
            .and_where(Expr::col("source_object_id").eq(Uuid::from(copy.reference.object)))
            .and_where(Expr::col("subject_id").eq(assignment.subject.0))
            .and_where(Expr::col("assignment_revision").eq(assignment.revision))
            .and_where(Expr::col("policy_id").eq(assignment.policy.id))
            .and_where(Expr::col("policy_revision").eq(assignment.policy.revision))
            .and_where(Expr::col("finalized_ns").eq(copy.finalized_ns()?))
            .take();
        with_pool!(self, query, |pool, sql, args| {
            let location: Uuid = sqlx::query_scalar_with(sql, args)
                .fetch_optional(pool)
                .await
                .map_err(uncertain)?
                .ok_or(StorageError::Conflict)?;
            Ok(Some((write, location.into())))
        })
    }
}
