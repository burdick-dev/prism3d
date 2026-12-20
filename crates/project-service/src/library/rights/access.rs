use std::collections::HashSet;

use axum::http::StatusCode;
use sqlx::PgConnection;
use uuid::Uuid;

use super::ApiError;

#[derive(serde::Serialize, Default)]
pub(in crate::library) struct Access {
    pub zip_export: String,
    pub restore: String,
    #[serde(skip)]
    remix: String,
}

fn permitted(decision: &str) -> bool {
    // The pre-review protocol remains available until the coordinated
    // client transition. Never extend it to a mixed, partially reviewed set.
    matches!(decision, "allowed" | "unreviewed")
}

fn require(decision: &str, message: &'static str) -> Result<(), ApiError> {
    if permitted(decision) {
        Ok(())
    } else {
        Err(ApiError(StatusCode::FORBIDDEN, message))
    }
}

impl Access {
    pub fn require_export(&self) -> Result<(), ApiError> {
        require(
            &self.zip_export,
            "Check ZIP export permission for every revision and dependency.",
        )
    }

    pub fn require_restore(&self) -> Result<(), ApiError> {
        require(
            &self.restore,
            "Check restore permission for every revision and dependency.",
        )
    }
}

async fn decisions(
    db: &mut PgConnection,
    project: Uuid,
    profile: Uuid,
    revisions: &[Uuid],
    snapshot: Option<Uuid>,
    independent_remixes: bool,
) -> Result<Vec<(Option<Uuid>, String, String)>, ApiError> {
    Ok(sqlx::query_as(include_str!("access.sql"))
        .bind(revisions)
        .bind(snapshot)
        .bind(project)
        .bind(profile)
        .bind(independent_remixes)
        .fetch_all(db)
        .await?)
}

pub(in crate::library) async fn remixable_parents(
    db: &mut PgConnection,
    project: Uuid,
    profile: Uuid,
    parents: &[Uuid],
) -> Result<HashSet<Uuid>, ApiError> {
    let rows = decisions(db, project, profile, parents, None, true).await?;
    Ok(rows
        .into_iter()
        .filter(|(_, action, decision)| action == "remix" && permitted(decision))
        .filter_map(|(root, _, _)| root)
        .collect())
}

async fn assess(
    db: &mut PgConnection,
    project: Uuid,
    profile: Uuid,
    revisions: &[Uuid],
    snapshot: Option<Uuid>,
) -> Result<Access, ApiError> {
    let rows = decisions(db, project, profile, revisions, snapshot, false).await?;
    let mut result = Access::default();
    for (_, action, decision) in rows {
        match action.as_str() {
            "zip_export" => result.zip_export = decision,
            "restore" => result.restore = decision,
            "remix" => result.remix = decision,
            _ => return Err(ApiError::internal("unknown usage decision")),
        }
    }
    Ok(result)
}

pub(in crate::library) async fn snapshot(
    db: &mut PgConnection,
    project: Uuid,
    profile: Uuid,
    snapshot: Uuid,
) -> Result<Access, ApiError> {
    assess(db, project, profile, &[], Some(snapshot)).await
}

pub(in crate::library) async fn copy_access(
    db: &mut PgConnection,
    project: Uuid,
    profile: Uuid,
    revision: Uuid,
) -> Result<Access, ApiError> {
    let access = assess(db, project, profile, &[revision], None).await?;
    // Starting another history is a new operation. The compatibility
    // exception for entirely unreviewed edits does not authorize a copy.
    if access.remix != "allowed" {
        return Err(ApiError(
            StatusCode::FORBIDDEN,
            "Review remix permission for the source revision and all its inputs.",
        ));
    }
    Ok(access)
}

pub(in crate::library) async fn check_remix(
    db: &mut PgConnection,
    project: Uuid,
    profile: Uuid,
    parent: Option<Uuid>,
    inputs: &[Uuid],
) -> Result<(), ApiError> {
    if parent.is_none() && inputs.is_empty() {
        return Ok(());
    }
    let revisions: Vec<_> = parent.into_iter().chain(inputs.iter().copied()).collect();
    let access = assess(db, project, profile, &revisions, None).await?;
    require(
        &access.remix,
        "Check remix permission for the parent and all input revisions.",
    )
}
