//! Read-only impact of a single proposed removal. Cross-profile sharing is
//! private: neither the result nor the underlying inventory is a browser DTO.
use std::collections::BTreeSet;

use sea_query::{
    CommonTableExpression, Expr, ExprTrait, JoinType, Query, SelectStatement, UnionType, WithClause,
};
use uuid::Uuid;

use super::{Error, Totals, inventory_at};
use crate::database::{Pool, Transaction, query_tx};

#[derive(Clone, Copy)]
pub enum Removal {
    Project(Uuid),
    /// The non-root edits from a current tip up to (but excluding) a fork.
    Branch {
        project: Uuid,
        tip: Uuid,
    },
    Artifact(Uuid),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, sqlx::Type)]
#[sqlx(type_name = "text", rename_all = "snake_case")]
pub enum Blocker {
    OtherMembers,
    Pinned,
    Snapshot,
    Dependency,
    Attachment,
    Production,
    RecordedPrint,
}

#[derive(Debug)]
pub enum Preview {
    Blocked(BTreeSet<Blocker>),
    /// Distinct selected payloads partitioned by surviving references. Even
    /// the last committed reference is not proof that a blob can be deleted.
    Impact {
        still_referenced: Totals,
        last_reference: Totals,
    },
}

struct Selection {
    location: Uuid,
    revisions: Option<SelectStatement>,
    artifact: Option<Uuid>,
    other_members: bool,
}

impl Removal {
    async fn select(self, tx: &mut Transaction<'_>, profile: Uuid) -> Result<Selection, Error> {
        match self {
            Self::Artifact(id) => {
                let query = Query::select()
                    .column("location_id")
                    .from("project_artifacts")
                    .and_where(Expr::col("id").eq(id))
                    .and_where(Expr::col("profile_id").eq(profile))
                    .and_where(Expr::col("location_id").is_not_null())
                    .take();
                let location = query_tx!(tx, query, query_scalar_with, fetch_optional)?
                    .ok_or(Error::NotFound)?;
                Ok(Selection {
                    location,
                    revisions: None,
                    artifact: Some(id),
                    other_members: false,
                })
            }
            Self::Project(project) => project_selection(tx, profile, project, None).await,
            Self::Branch { project, tip } => {
                project_selection(tx, profile, project, Some(tip)).await
            }
        }
    }
}

async fn project_selection(
    tx: &mut Transaction<'_>,
    profile: Uuid,
    project: Uuid,
    tip: Option<Uuid>,
) -> Result<Selection, Error> {
    let other_members = Query::select()
        .expr(Expr::val(1))
        .from("project_members")
        .and_where(Expr::col("project_id").equals(("p", "id")))
        .and_where(Expr::col("profile_id").ne(profile))
        .take();
    let query = Query::select()
        .column(("p", "location_id"))
        .expr(Expr::exists(other_members))
        .from_as("projects", "p")
        .join_as(
            JoinType::InnerJoin,
            "project_members",
            "m",
            Expr::col(("m", "project_id")).equals(("p", "id")),
        )
        .and_where(Expr::col(("p", "id")).eq(project))
        .and_where(Expr::col(("m", "profile_id")).eq(profile))
        .and_where(Expr::col(("m", "access")).eq("write"))
        .take();
    let (location, other_members): (Uuid, bool) =
        query_tx!(tx, query, query_as_with, fetch_optional)?.ok_or(Error::NotFound)?;
    let revisions = selected_revisions(project, tip);
    let exists = Query::select().expr(Expr::exists(revisions.clone())).take();
    let has_revisions: bool = query_tx!(tx, exists, query_scalar_with, fetch_one)?;
    if !has_revisions {
        return Err(Error::NotFound);
    }
    Ok(Selection {
        location,
        revisions: Some(revisions),
        artifact: None,
        other_members: other_members && tip.is_none(),
    })
}

// Use the same relation for validation, blockers and byte accounting. Binding
// the project and tip instead of every chosen ID keeps large selections bounded.
fn selected_revisions(project: Uuid, tip: Option<Uuid>) -> SelectStatement {
    let mut revisions = Query::select();
    revisions
        .column(("r", "id"))
        .from_as("project_file_revisions", "r")
        .join_as(
            JoinType::InnerJoin,
            "project_files",
            "f",
            Expr::col(("f", "id")).equals(("r", "file_id")),
        )
        .and_where(Expr::col(("f", "project_id")).eq(project));
    let Some(tip) = tip else {
        return revisions;
    };

    let children = Query::select()
        .expr(Expr::val(1))
        .from_as("project_file_revisions", "child")
        .and_where(Expr::col(("child", "parent_revision_id")).equals(("r", "id")))
        .take();
    // The seed must be a current non-root tip. A walk stops before a surviving
    // sibling's parent, and never consumes the original.
    revisions
        .column(("r", "parent_revision_id"))
        .and_where(Expr::col(("r", "id")).eq(tip))
        .and_where(Expr::col(("r", "parent_revision_id")).is_not_null())
        .and_where(Expr::exists(children).not());
    let parents = Query::select()
        .columns([("r", "id"), ("r", "parent_revision_id")])
        .from("tail")
        .join_as(
            JoinType::InnerJoin,
            "project_file_revisions",
            "r",
            Expr::col(("r", "id")).equals(("tail", "parent")),
        )
        .join_as(
            JoinType::LeftJoin,
            "project_file_revisions",
            "sibling",
            Expr::col(("sibling", "parent_revision_id"))
                .equals(("r", "id"))
                .and(Expr::col(("sibling", "id")).not_equals(("tail", "id"))),
        )
        .and_where(Expr::col(("r", "parent_revision_id")).is_not_null())
        .and_where(Expr::col(("sibling", "id")).is_null())
        .take();
    let tail = CommonTableExpression::new()
        .table_name("tail")
        .columns(["id", "parent"])
        .query(revisions.union(UnionType::Distinct, parents).take())
        .to_owned();
    Query::select()
        .column("id")
        .from("tail")
        .with_cte(WithClause::new().recursive(true).cte(tail).to_owned())
        .take()
}

fn blocker(kind: &'static str, exists: Expr) -> SelectStatement {
    Query::select()
        .expr(Expr::val(kind))
        .and_where(exists)
        .take()
}

fn chosen_ids() -> SelectStatement {
    Query::select().column("id").from("chosen").take()
}

fn references_to_chosen(table: &'static str, reference: &'static str) -> SelectStatement {
    Query::select()
        .expr(Expr::val(1))
        .from_as(table, "ref")
        .inner_join(
            "chosen",
            Expr::col(("ref", reference)).equals(("chosen", "id")),
        )
        .take()
}

async fn blockers(
    tx: &mut Transaction<'_>,
    selection: &Selection,
) -> Result<BTreeSet<Blocker>, sqlx::Error> {
    let revisions = selection.revisions.clone().unwrap_or_else(|| {
        Query::select()
            .column("id")
            .from("project_file_revisions")
            .and_where(Expr::val(false))
            .take()
    });
    let chosen = CommonTableExpression::new()
        .table_name("chosen")
        .query(revisions)
        .to_owned();
    // Internal links are not blockers when both ends go away together.
    let dependent = references_to_chosen("project_revision_edges", "source")
        .and_where(Expr::col(("ref", "child")).not_in_subquery(chosen_ids()))
        .take();
    let copy = references_to_chosen("project_file_revisions", "source_revision_id")
        .and_where(Expr::col(("ref", "id")).not_in_subquery(chosen_ids()))
        .take();
    let snapshot = references_to_chosen("project_snapshot_entries", "revision_id");
    let pinned_revision = references_to_chosen("project_file_revisions", "id")
        .and_where(Expr::col(("ref", "pinned")))
        .take();
    let pinned_artifact = Query::select()
        .expr(Expr::val(1))
        .from("project_artifacts")
        .and_where(Expr::col("id").eq(selection.artifact))
        .and_where(Expr::col("pinned"))
        .take();
    let attachment = Query::select()
        .expr(Expr::val(1))
        .from("project_file_revisions")
        .and_where(Expr::col("source_artifact_id").eq(selection.artifact))
        .take();
    let production = Query::select()
        .expr(
            Expr::case(
                Expr::col("state").eq(Expr::val("printed").as_enum("project_hold_state")),
                "recorded_print",
            )
            .finally("production"),
        )
        .from("project_production_references")
        .and_where(Expr::col("state").ne(Expr::val("released").as_enum("project_hold_state")))
        .and_where(
            Expr::col("revision_id")
                .in_subquery(chosen_ids())
                .or(Expr::col("artifact_id").eq(selection.artifact)),
        )
        .take();
    let query = blocker("dependency", Expr::exists(dependent).or(Expr::exists(copy)))
        .union(
            UnionType::Distinct,
            blocker("snapshot", Expr::exists(snapshot)),
        )
        .union(
            UnionType::Distinct,
            blocker(
                "pinned",
                Expr::exists(pinned_revision).or(Expr::exists(pinned_artifact)),
            ),
        )
        .union(
            UnionType::Distinct,
            blocker("attachment", Expr::exists(attachment)),
        )
        .union(UnionType::Distinct, production)
        .with_cte(chosen)
        .take();
    let blockers = query_tx!(tx, query, query_scalar_with, fetch_all)?;
    Ok(blockers.into_iter().collect())
}

/// Previews the effect of removing references in one database snapshot.
/// The result is for trusted Projects code, not authority to remove a record,
/// working file or storage object.
///
/// # Errors
/// Returns an error for an inaccessible or missing selection, inconsistent
/// stored payload metadata, or a failed database read.
pub async fn preview(pool: &Pool, profile: Uuid, target: Removal) -> Result<Preview, Error> {
    let mut tx = pool.read().await?;
    let selection = target.select(&mut tx, profile).await?;
    let mut blockers = blockers(&mut tx, &selection).await?;
    if selection.other_members {
        blockers.insert(Blocker::OtherMembers);
    }
    if !blockers.is_empty() {
        return Ok(Preview::Blocked(blockers));
    }
    let inventory = inventory_at(
        &mut tx,
        &[selection.location],
        selection.revisions,
        selection.artifact,
    )
    .await?;
    tx.commit().await?;
    Ok(Preview::Impact {
        still_referenced: inventory.totals(|blob| blob.selected && blob.outside_selection)?,
        last_reference: inventory.totals(|blob| blob.selected && !blob.outside_selection)?,
    })
}
