//! A scope overrides one complete rule per file kind. Other kinds continue
//! to follow the parent scope, including after a project changes locations.
mod api;
mod history;

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use sqlx::{PgTransaction, types::Json};
use uuid::Uuid;

use super::ApiError;
pub(super) use api::routes;
pub(super) use history::Revision;

const KINDS: [&str; 8] = [
    "source", "exchange", "mesh", "print", "sliced", "document", "image", "other",
];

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
        sqlx::query_as(
            "select s.revision_rules as workshop, coalesce(l.revision_rules,'{}') as location,
                    coalesce(p.revision_rules,'{}') as project, coalesce(p.location_revision,l.id) as binding
             from project_storage_settings s
             left join projects p on p.id=$1
             left join project_storage_locations l on l.id=coalesce(p.location_id,$2)
             where s.singleton and ($1 is null or p.id is not null) and ($2 is null or l.id is not null)",
        )
        .bind(project)
        .bind(location)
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
    sqlx::query("select singleton from project_storage_settings where singleton for share")
        .execute(&mut **tx)
        .await?;
    Ok(Layers::project(tx, project).await?.revision() == revision)
}
