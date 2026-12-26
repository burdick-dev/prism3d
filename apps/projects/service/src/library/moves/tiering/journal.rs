//! The assignment revision names a single immutable selection. Recording
//! the receipt is part of the Projects switch, not an acknowledgement
//! sent after it. Never let an older attempt overwrite a newer approval.
use chrono::{DateTime, Utc};
use prism3d_storage::registry::{PolicyAssignment, PolicySubject, PolicyVersion};
use sea_query::{Asterisk, Expr, ExprTrait, Func, LockType, Order, Query, UpdateStatement};
use uuid::Uuid;

use super::{ProjectTierStep, Selection, StorageError, Transaction, database};
use crate::database::{Pool, query_pool, query_tx};
use crate::library::{managed, settings};

const MOVES: &str = "project_tier_moves";

#[cfg(test)]
mod tests;

/// One current receipt per project. Count only by stage, not by user,
/// destination or policy; no private identifiers or sizes are returned.
#[derive(Default, serde::Serialize)]
pub(in crate::library) struct MoveTotals {
    waiting: i64,
    admitted: i64,
    blocked: i64,
    incomplete: i64,
    switched: i64,
}

pub(in crate::library) async fn move_totals(pool: &Pool) -> Result<MoveTotals, sqlx::Error> {
    let admitted = Expr::col("destination_id").is_not_null();
    let blocked = Expr::col("blocked_step").is_not_null();
    let mut query = Query::select();
    query
        .column("switched")
        .expr(admitted.clone())
        .expr(blocked.clone())
        .expr(Func::count(Expr::col(Asterisk)))
        .from(MOVES)
        .group_by_col("switched")
        .add_group_by([admitted, blocked]);
    let rows: Vec<(bool, bool, bool, i64)> = query_pool!(pool, query, query_as_with, fetch_all)?;
    let mut totals = MoveTotals::default();
    for (switched, admitted, blocked, count) in rows {
        match (switched, admitted, blocked) {
            (true, _, _) => totals.switched = count,
            (false, false, false) => totals.waiting = count,
            (false, true, false) => totals.admitted = count,
            (false, false, true) => totals.blocked = count,
            (false, true, true) => totals.incomplete = count,
        }
    }
    Ok(totals)
}

#[derive(sqlx::FromRow)]
pub(super) struct Approval {
    pub project_id: Uuid,
    pub operation_id: Uuid,
    pub profile_id: Uuid,
    policy_id: Uuid,
    policy_revision: Uuid,
    pub source_id: Uuid,
    pub location_revision: Uuid,
    fingerprint: Vec<u8>,
    eligible_since: DateTime<Utc>,
    pub destination_id: Option<Uuid>,
    pub switched: bool,
    pub blocked_step: Option<ProjectTierStep>,
}

impl Approval {
    pub(super) fn assignment(&self) -> PolicyAssignment {
        PolicyAssignment {
            subject: PolicySubject(self.project_id),
            policy: PolicyVersion {
                id: self.policy_id,
                revision: self.policy_revision,
            },
            revision: self.operation_id,
        }
    }

    pub(super) fn matches(&self, current: &Selection) -> bool {
        self.fingerprint == current.fingerprint
            && self.eligible_since == DateTime::<Utc>::from(current.eligible_since)
    }

    fn pending(&self) -> UpdateStatement {
        Query::update()
            .table(MOVES)
            .and_where(Expr::col("project_id").eq(self.project_id))
            .and_where(Expr::col("operation_id").eq(self.operation_id))
            .and_where(Expr::col("switched").eq(false))
            .take()
    }

    /// Commit before opening either backend. Once admitted, retry against
    /// the same reservations even if they consumed the last free bytes.
    pub(super) async fn start(
        &self,
        pool: &Pool,
        destination: Uuid,
        selection: &Selection,
    ) -> Result<(), StorageError> {
        let mut tx = pool.begin().await.map_err(database)?;
        settings::reserve(&mut tx, destination)
            .await
            .map_err(super::refusal)?;
        // Another attempt may have admitted these inputs since selection.
        // Serialize on the operation before deciding whether to create holds.
        let current = Query::select()
            .column("destination_id")
            .from(MOVES)
            .and_where(Expr::col("operation_id").eq(self.operation_id))
            .and_where(Expr::col("switched").eq(false))
            .lock(LockType::Update)
            .take();
        let admitted: Option<Uuid> = query_tx!(&mut tx, current, query_scalar_with, fetch_optional)
            .map_err(database)?
            .ok_or(StorageError::Conflict)?;
        if admitted.is_some_and(|id| id != destination) {
            return Err(StorageError::Conflict);
        }
        let query = self
            .pending()
            .value("destination_id", destination)
            .value("blocked_step", None::<i16>)
            .take();
        exact(
            query_tx!(&mut tx, query, query_with, execute)
                .map_err(database)?
                .rows_affected(),
        )?;
        if admitted.is_none() {
            self.hold_inputs(&mut tx, selection).await?;
        }
        tx.commit().await.map_err(database)
    }

    async fn hold_inputs(
        &self,
        tx: &mut Transaction<'_>,
        selection: &Selection,
    ) -> Result<(), StorageError> {
        for batch in selection.references.chunks(managed::DIGEST_BATCH) {
            let mut insert = Query::insert();
            insert
                .into_table("project_tier_inputs")
                .columns(["operation_id", "digest"]);
            for reference in batch {
                insert.values_panic([
                    Expr::val(self.operation_id),
                    Expr::val(reference.content.sha256.to_vec()),
                ]);
            }
            let added = query_tx!(tx, insert, query_with, execute).map_err(database)?;
            if usize::try_from(added.rows_affected()) != Ok(batch.len()) {
                return Err(StorageError::Uncertain);
            }
        }
        Ok(())
    }

    pub(super) async fn finish(
        &self,
        tx: &mut Transaction<'_>,
        destination: Uuid,
    ) -> Result<(), StorageError> {
        let release = Query::delete()
            .from_table("project_tier_inputs")
            .and_where(Expr::col("operation_id").eq(self.operation_id))
            .take();
        query_tx!(tx, release, query_with, execute).map_err(database)?;
        let query = self
            .pending()
            .and_where(Expr::col("destination_id").eq(destination))
            .value("switched", true)
            .value("blocked_step", None::<i16>)
            .take();
        exact(
            query_tx!(tx, query, query_with, execute)
                .map_err(database)?
                .rows_affected(),
        )
    }

    pub(super) async fn report(
        &self,
        pool: &Pool,
        step: Option<ProjectTierStep>,
    ) -> Result<bool, StorageError> {
        let query = self
            .pending()
            .value("blocked_step", step.map(|value| value as i16))
            .take();
        Ok(query_pool!(pool, query, query_with, execute)
            .map_err(database)?
            .rows_affected()
            == 1)
    }
}

fn exact(count: u64) -> Result<(), StorageError> {
    if count == 1 {
        Ok(())
    } else {
        Err(StorageError::Conflict)
    }
}

pub(super) async fn load(
    tx: &mut Transaction<'_>,
    project: Uuid,
) -> Result<Option<Approval>, StorageError> {
    let query = Query::select()
        .columns([
            "project_id",
            "operation_id",
            "profile_id",
            "policy_id",
            "policy_revision",
            "source_id",
            "location_revision",
            "fingerprint",
            "eligible_since",
            "destination_id",
            "switched",
            "blocked_step",
        ])
        .from(MOVES)
        .and_where(Expr::col("project_id").eq(project))
        .take();
    query_tx!(tx, query, query_as_with, fetch_optional).map_err(database)
}

pub(super) async fn withdraw(
    tx: &mut Transaction<'_>,
    assignment: PolicyAssignment,
) -> Result<(), StorageError> {
    let query = Query::delete()
        .from_table(MOVES)
        .and_where(Expr::col("project_id").eq(assignment.subject.0))
        .and_where(Expr::col("operation_id").eq(assignment.revision))
        .take();
    exact(
        query_tx!(tx, query, query_with, execute)
            .map_err(database)?
            .rows_affected(),
    )
}

pub(super) async fn save(
    tx: &mut Transaction<'_>,
    assignment: PolicyAssignment,
    profile: Uuid,
    source: Uuid,
    revision: Uuid,
    selection: &Selection,
) -> Result<(), StorageError> {
    let previous = Query::delete()
        .from_table(MOVES)
        .and_where(Expr::col("project_id").eq(assignment.subject.0))
        .take();
    query_tx!(tx, previous, query_with, execute).map_err(database)?;
    let query = Query::insert()
        .into_table(MOVES)
        .columns([
            "project_id",
            "operation_id",
            "profile_id",
            "policy_id",
            "policy_revision",
            "source_id",
            "location_revision",
            "fingerprint",
            "eligible_since",
        ])
        .values_panic([
            Expr::val(assignment.subject.0),
            Expr::val(assignment.revision),
            Expr::val(profile),
            Expr::val(assignment.policy.id),
            Expr::val(assignment.policy.revision),
            Expr::val(source),
            Expr::val(revision),
            Expr::val(selection.fingerprint.to_vec()),
            Expr::val(DateTime::<Utc>::from(selection.eligible_since)),
        ])
        .take();
    exact(
        query_tx!(tx, query, query_with, execute)
            .map_err(database)?
            .rows_affected(),
    )
}

pub(super) async fn next(pool: &Pool, after: Option<Uuid>) -> Result<Option<Uuid>, StorageError> {
    let mut query = Query::select();
    query
        .column("project_id")
        .from(MOVES)
        .and_where(Expr::col("switched").eq(false))
        .order_by("project_id", Order::Asc)
        .limit(1);
    if let Some(last) = after {
        query.and_where(Expr::col("project_id").gt(last));
    }
    query_pool!(pool, query, query_scalar_with, fetch_optional).map_err(database)
}
