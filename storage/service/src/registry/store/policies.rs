use std::time::Duration;

use prism3d_contracts::storage::objects_v1::{OwnerId, StorageError};
use sea_query::Order;

use super::{Expr, ExprTrait, PostgresQueryBuilder, Query, SqliteQueryBuilder, SqlxBinder};
use super::{RegistryError, Store, Uuid, edit_error};
use crate::registry::writes::uncertain;
use crate::registry::{
    PlacementPolicy, PolicyAssignment, PolicySubject, PolicyVersion, SavedPolicy, TierTransition,
    TierTrigger,
};

const POLICIES: &str = "storage_policies";
const ASSIGNMENTS: &str = "storage_policy_assignments";
const COLUMNS: [&str; 7] = [
    "id",
    "revision",
    "name",
    "initial_id",
    "destination_id",
    "age_ns",
    "available_bytes",
];

#[derive(sqlx::FromRow)]
struct PolicyRow {
    id: Uuid,
    revision: Uuid,
    name: String,
    initial_id: Uuid,
    destination_id: Option<Uuid>,
    age_ns: Option<i64>,
    available_bytes: Option<i64>,
}

impl PolicyRow {
    fn decode(self) -> Result<SavedPolicy, StorageError> {
        let transition = match (self.destination_id, self.age_ns, self.available_bytes) {
            (None, None, None) => None,
            (Some(destination), Some(age), None) => Some(TierTransition {
                destination: destination.into(),
                trigger: TierTrigger::Age(Duration::from_nanos(
                    u64::try_from(age).map_err(uncertain)?,
                )),
            }),
            (Some(destination), None, Some(limit)) => Some(TierTransition {
                destination: destination.into(),
                trigger: TierTrigger::AvailableBytesAtMost(
                    u64::try_from(limit).map_err(uncertain)?,
                ),
            }),
            _ => return Err(StorageError::Uncertain),
        };
        Ok(SavedPolicy {
            version: PolicyVersion {
                id: self.id,
                revision: self.revision,
            },
            name: self.name,
            placement: PlacementPolicy {
                initial: self.initial_id.into(),
                transition,
            },
        })
    }
}

fn version_is(version: PolicyVersion) -> Expr {
    Expr::col("id")
        .eq(version.id)
        .and(Expr::col("revision").eq(version.revision))
}

fn subject_is(owner: OwnerId, subject: PolicySubject) -> Expr {
    Expr::col("owner_id")
        .eq(Uuid::from(owner))
        .and(Expr::col("subject_id").eq(subject.0))
}

fn assignment_is(owner: OwnerId, assignment: PolicyAssignment) -> Expr {
    subject_is(owner, assignment.subject)
        .and(Expr::col("revision").eq(assignment.revision))
        .and(Expr::col("policy_id").eq(assignment.policy.id))
        .and(Expr::col("policy_revision").eq(assignment.policy.revision))
}

pub(super) fn accepted(owner: OwnerId, assignment: PolicyAssignment) -> sea_query::SelectStatement {
    let selected = Query::select()
        .column("subject_id")
        .from(ASSIGNMENTS)
        .and_where(assignment_is(owner, assignment))
        .lock(sea_query::LockType::Share)
        .take();
    Query::select()
        .columns(COLUMNS)
        .from(POLICIES)
        .and_where(version_is(assignment.policy))
        .and_where(Expr::exists(selected))
        .lock(sea_query::LockType::Share)
        .take()
}

fn assignment_error(error: RegistryError) -> StorageError {
    match error {
        RegistryError::Conflict => StorageError::Conflict,
        other => uncertain(other),
    }
}

impl Store {
    async fn change_policy(&self, query: &impl SqlxBinder) -> Result<(), RegistryError> {
        with_pool!(self, query, |pool, sql, args| {
            let row = sqlx::query_with(sql, args)
                .execute(pool)
                .await
                .map_err(edit_error)?;
            if row.rows_affected() != 1 {
                return Err(RegistryError::Conflict);
            }
            Ok(())
        })
    }

    pub(in crate::registry) async fn policies(&self) -> Result<Vec<SavedPolicy>, StorageError> {
        self.choices(None).await
    }

    pub(in crate::registry) async fn choices(
        &self,
        source: Option<Uuid>,
    ) -> Result<Vec<SavedPolicy>, StorageError> {
        let mut query = Query::select();
        query
            .columns(COLUMNS)
            .from(POLICIES)
            .order_by("name", Order::Asc);
        if let Some(id) = source {
            query.and_where(Expr::col("initial_id").eq(id));
        }
        with_pool!(self, query, |pool, sql, args| {
            let rows: Vec<PolicyRow> = sqlx::query_as_with(sql, args)
                .fetch_all(pool)
                .await
                .map_err(uncertain)?;
            rows.into_iter().map(PolicyRow::decode).collect()
        })
    }

    pub(in crate::registry) async fn save_policy(
        &self,
        saved: &SavedPolicy,
        previous: Option<PolicyVersion>,
    ) -> Result<(), RegistryError> {
        let initial = Uuid::from(saved.placement.initial);
        let transition = saved.placement.transition;
        let destination = transition.map(|rule| Uuid::from(rule.destination));
        let (age, available) = match transition.map(|rule| rule.trigger) {
            None => (None, None),
            Some(TierTrigger::Age(duration)) => {
                let Ok(nanos) = i64::try_from(duration.as_nanos()) else {
                    return Err(RegistryError::Conflict);
                };
                (Some(nanos), None)
            }
            Some(TierTrigger::AvailableBytesAtMost(limit)) => {
                let Ok(bytes) = i64::try_from(limit) else {
                    return Err(RegistryError::Conflict);
                };
                (None, Some(bytes))
            }
        };
        let name = saved.name.as_str();
        let key = name.to_lowercase();
        if let Some(version) = previous {
            let query = Query::update()
                .table(POLICIES)
                .value("revision", saved.version.revision)
                .value("name", name)
                .value("name_key", key)
                .value("initial_id", initial)
                .value("destination_id", destination)
                .value("age_ns", age)
                .value("available_bytes", available)
                .and_where(version_is(version))
                .take();
            self.change_policy(&query).await
        } else {
            let query = Query::insert()
                .into_table(POLICIES)
                .columns(COLUMNS.into_iter().chain(["name_key"]))
                .values_panic([
                    saved.version.id.into(),
                    saved.version.revision.into(),
                    name.into(),
                    initial.into(),
                    destination.into(),
                    age.into(),
                    available.into(),
                    key.into(),
                ])
                .take();
            self.change_policy(&query).await
        }
    }

    pub(in crate::registry) async fn remove_policy(
        &self,
        version: PolicyVersion,
    ) -> Result<(), RegistryError> {
        let query = Query::delete()
            .from_table(POLICIES)
            .and_where(version_is(version))
            .take();
        self.change_policy(&query).await
    }

    pub(in crate::registry) async fn assignment(
        &self,
        owner: OwnerId,
        subject: PolicySubject,
    ) -> Result<Option<PolicyAssignment>, StorageError> {
        let query = Query::select()
            .columns(["revision", "policy_id", "policy_revision"])
            .from(ASSIGNMENTS)
            .and_where(subject_is(owner, subject))
            .take();
        with_pool!(self, query, |pool, sql, args| {
            let row: Option<(Uuid, Uuid, Uuid)> = sqlx::query_as_with(sql, args)
                .fetch_optional(pool)
                .await
                .map_err(uncertain)?;
            Ok(row.map(|(revision, id, policy_revision)| PolicyAssignment {
                subject,
                revision,
                policy: PolicyVersion {
                    id,
                    revision: policy_revision,
                },
            }))
        })
    }

    pub(in crate::registry) async fn assign(
        &self,
        owner: OwnerId,
        assignment: PolicyAssignment,
        previous: Option<PolicyAssignment>,
    ) -> Result<(), StorageError> {
        let policy = assignment.policy;
        // Never accept an edit between a separate version lookup and save.
        let mut selected = Query::select();
        selected.from(POLICIES).and_where(version_is(policy));
        let result = if let Some(prior) = previous {
            let query = Query::update()
                .table(ASSIGNMENTS)
                .value("revision", assignment.revision)
                .value("policy_id", policy.id)
                .value("policy_revision", policy.revision)
                .and_where(assignment_is(owner, prior))
                .and_where(Expr::exists(selected.column("id").take()))
                .take();
            self.change_policy(&query).await
        } else {
            selected
                .exprs([
                    Expr::val(Uuid::from(owner)),
                    Expr::val(assignment.subject.0),
                    Expr::val(assignment.revision),
                ])
                .columns(["id", "revision"]);
            let query = Query::insert()
                .into_table(ASSIGNMENTS)
                .columns([
                    "owner_id",
                    "subject_id",
                    "revision",
                    "policy_id",
                    "policy_revision",
                ])
                .select_from(selected)
                .expect("the selected assignment supplies all five fields")
                .take();
            self.change_policy(&query).await
        };
        result.map_err(assignment_error)
    }

    pub(in crate::registry) async fn resolve_policy(
        &self,
        owner: OwnerId,
        assignment: PolicyAssignment,
    ) -> Result<PlacementPolicy, StorageError> {
        let query = accepted(owner, assignment);
        with_pool!(self, query, |pool, sql, args| {
            let row: PolicyRow = sqlx::query_as_with(sql, args)
                .fetch_optional(pool)
                .await
                .map_err(uncertain)?
                .ok_or(StorageError::Conflict)?;
            Ok(row.decode()?.placement)
        })
    }

    pub(in crate::registry) async fn hold_assignment(
        &self,
        owner: OwnerId,
        assignment: PolicyAssignment,
    ) -> Result<Box<dyn Send>, StorageError> {
        // SQLite must reserve the writer before checking. On PostgreSQL
        // accepted() takes FOR SHARE on both the assignment and the policy.
        let begin = match self {
            Store::Sqlite(_) => "BEGIN IMMEDIATE",
            Store::Postgres(_) => "BEGIN",
        };
        let query = accepted(owner, assignment);
        with_pool!(self, query, |pool, sql, args| {
            let mut tx = pool.begin_with(begin).await.map_err(uncertain)?;
            sqlx::query_with(sql, args)
                .fetch_optional(&mut *tx)
                .await
                .map_err(uncertain)?
                .ok_or(StorageError::Conflict)?;
            // No Storage change to commit. SQLx rolls back on drop, including
            // when the owner's future is cancelled.
            Ok(Box::new(tx))
        })
    }

    pub(in crate::registry) async fn unassign(
        &self,
        owner: OwnerId,
        assignment: PolicyAssignment,
    ) -> Result<(), StorageError> {
        let query = Query::delete()
            .from_table(ASSIGNMENTS)
            .and_where(assignment_is(owner, assignment))
            .take();
        self.change_policy(&query).await.map_err(assignment_error)
    }
}
