//! A scope overrides one complete rule per file kind. Other kinds continue
//! to follow the parent scope, including after a project changes locations.
mod api;
mod history;

use std::collections::BTreeMap;

use sea_query::{Expr, ExprTrait, Func, JoinType, LockType, PostgresQueryBuilder, Query};
use sea_query_sqlx::SqlxBinder;
use serde::{Deserialize, Serialize};
use sqlx::{AssertSqlSafe, PgTransaction, types::Json};
use uuid::Uuid;

use super::ApiError;
pub(super) use api::routes;
pub(super) use history::Revision;

const KINDS: [&str; 8] = [
    "source", "exchange", "mesh", "print", "sliced", "document", "image", "other",
];

const SETTINGS: &str = "project_storage_settings";
const LOCATIONS: &str = "project_storage_locations";
const PROJECTS: &str = "projects";

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Capture {
    Manual,
    Every,
    Session,
    Scheduled,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Retention {
    All,
    Last,
    Days,
    Progressive,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Presentation {
    Individual,
    Sessions,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Rule {
    capture: Capture,
    minutes: u16,
    retention: Retention,
    amount: u16,
    presentation: Presentation,
}

impl Default for Rule {
    fn default() -> Self {
        Self {
            capture: Capture::Manual,
            minutes: 30,
            retention: Retention::All,
            amount: 10,
            presentation: Presentation::Individual,
        }
    }
}

impl Rule {
    pub(super) fn automatic(self) -> bool {
        !matches!(self.capture, Capture::Manual)
    }

    /// A due capture carries its minimum quiet time to the final snapshot.
    pub(super) fn due(self, quiet_seconds: u64, revision_age: i64) -> Option<u64> {
        let interval = u64::from(self.minutes) * 60;
        match self.capture {
            Capture::Manual => None,
            Capture::Every => Some(0),
            Capture::Session => (quiet_seconds >= interval).then_some(interval),
            Capture::Scheduled => u64::try_from(revision_age)
                .is_ok_and(|age| age >= interval)
                .then_some(0),
        }
    }
}

#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
struct Rules {
    version: Uuid,
    overrides: BTreeMap<String, Rule>,
}

#[derive(Clone, Copy)]
enum Scope {
    Workshop,
    Location(Uuid),
    Project(Uuid),
}

#[derive(sqlx::FromRow)]
pub(super) struct Layers {
    workshop: Json<Rules>,
    location: Json<Rules>,
    project: Json<Rules>,
    binding: Option<Uuid>,
}

#[derive(Serialize)]
struct Effective {
    source: &'static str,
    policy: Rule,
}

impl Layers {
    async fn load(tx: &mut PgTransaction<'_>, scope: Scope) -> Result<Self, ApiError> {
        let (project, location) = match scope {
            Scope::Workshop => (None, None),
            Scope::Location(id) => (None, Some(id)),
            Scope::Project(id) => (Some(id), None),
        };
        let empty_rules = Expr::val(serde_json::json!({}));
        let (sql, args) = Query::select()
            .expr_as(Expr::col(("s", "revision_rules")), "workshop")
            .expr_as(
                Func::coalesce([Expr::col(("l", "revision_rules")), empty_rules.clone()]),
                "location",
            )
            .expr_as(
                Func::coalesce([Expr::col(("p", "revision_rules")), empty_rules]),
                "project",
            )
            .expr_as(
                Func::coalesce([
                    Expr::col(("p", "location_revision")),
                    Expr::col(("l", "id")),
                ]),
                "binding",
            )
            .from_as(SETTINGS, "s")
            .join_as(
                JoinType::LeftJoin,
                PROJECTS,
                "p",
                Expr::col(("p", "id")).eq(project),
            )
            .join_as(
                JoinType::LeftJoin,
                LOCATIONS,
                "l",
                Expr::col(("l", "id")).eq(Func::coalesce([
                    Expr::col(("p", "location_id")),
                    Expr::val(location),
                ])),
            )
            .and_where(Expr::col(("s", "singleton")))
            .and_where(
                Expr::val(project)
                    .is_null()
                    .or(Expr::col(("p", "id")).is_not_null()),
            )
            .and_where(
                Expr::val(location)
                    .is_null()
                    .or(Expr::col(("l", "id")).is_not_null()),
            )
            .build_sqlx(PostgresQueryBuilder);
        sqlx::query_as_with(AssertSqlSafe(sql), args)
            .fetch_optional(&mut **tx)
            .await?
            .ok_or_else(ApiError::not_found)
    }

    pub(super) async fn project(tx: &mut PgTransaction<'_>, id: Uuid) -> Result<Self, ApiError> {
        Self::load(tx, Scope::Project(id)).await
    }

    // Include inherited decisions and even a round trip back to the same drive.
    pub(super) fn revision(&self) -> String {
        format!(
            "{}:{}:{}:{}",
            self.workshop.version,
            self.location.version,
            self.project.version,
            self.binding.unwrap_or_default()
        )
    }

    fn effective(&self, kind: &str) -> Effective {
        for (source, rules) in [
            ("project", &self.project),
            ("location", &self.location),
            ("workshop", &self.workshop),
        ] {
            if let Some(&policy) = rules.overrides.get(kind) {
                return Effective { source, policy };
            }
        }
        Effective {
            source: "default",
            policy: Rule::default(),
        }
    }

    pub(super) fn rule(&self, kind: &str) -> Rule {
        self.effective(kind).policy
    }
}

/// All policy updates take the singleton lock. Check again after staging,
/// under the writer lock, without holding either across storage operations.
pub(super) async fn unchanged(
    tx: &mut PgTransaction<'_>,
    project: Uuid,
    revision: &str,
) -> Result<bool, ApiError> {
    let (sql, args) = Query::select()
        .column("singleton")
        .from(SETTINGS)
        .and_where(Expr::col("singleton"))
        .lock(LockType::Share)
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut **tx)
        .await?;
    Ok(Layers::project(tx, project).await?.revision() == revision)
}
