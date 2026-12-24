//! Read-only impact of a single proposed removal. Cross-profile sharing is
//! private: neither the result nor the underlying inventory is a browser DTO.
use std::collections::BTreeSet;

use sea_query::{
    CommonTableExpression, Expr, ExprTrait, Func, JoinType, PostgresQueryBuilder, Query,
    SelectStatement, UnionType,
};
use sea_query_sqlx::SqlxBinder;
use sqlx::{AssertSqlSafe, PgPool, PgTransaction};
use uuid::Uuid;

use super::{Error, Totals, inventory_at, snapshot};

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
    revisions: Vec<Uuid>,
    artifact: Option<Uuid>,
    other_members: bool,
}

impl Removal {
    async fn select(self, tx: &mut PgTransaction<'_>, profile: Uuid) -> Result<Selection, Error> {
        match self {
            Self::Artifact(id) => {
                let (sql, args) = Query::select()
                    .column("location_id")
                    .from("project_artifacts")
                    .and_where(Expr::col("id").eq(id))
                    .and_where(Expr::col("profile_id").eq(profile))
                    .and_where(Expr::col("location_id").is_not_null())
                    .build_sqlx(PostgresQueryBuilder);
                let location = sqlx::query_scalar_with(AssertSqlSafe(sql), args)
                    .fetch_optional(&mut **tx)
                    .await?
                    .ok_or(Error::NotFound)?;
                Ok(Selection {
                    location,
                    revisions: Vec::new(),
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
    tx: &mut PgTransaction<'_>,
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
    let (sql, args) = Query::select()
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
        .build_sqlx(PostgresQueryBuilder);
    let (location, other_members): (Uuid, bool) = sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or(Error::NotFound)?;
    // The recursive tail must stop before the first surviving fork, not just at the root.
    // ast-grep-ignore: owner-handwritten-query
    let revisions = sqlx::query_scalar(include_str!("selection.sql"))
        .bind(project)
        .bind(tip)
        .fetch_all(&mut **tx)
        .await?;
    if revisions.is_empty() {
        return Err(Error::NotFound);
    }
    Ok(Selection {
        location,
        revisions,
        artifact: None,
        other_members: other_members && tip.is_none(),
    })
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
    tx: &mut PgTransaction<'_>,
    selection: &Selection,
) -> Result<BTreeSet<Blocker>, sqlx::Error> {
    let chosen = CommonTableExpression::new()
        .table_name("chosen")
        .query(
            Query::select()
                .expr_as(Func::cust("unnest").arg(selection.revisions.clone()), "id")
                .take(),
        )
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
                Expr::col("state").eq(Expr::val("printed").cast_as("project_hold_state")),
                "recorded_print",
            )
            .finally("production"),
        )
        .from("project_production_references")
        .and_where(Expr::col("state").ne(Expr::val("released").cast_as("project_hold_state")))
        .and_where(
            Expr::col("revision_id")
                .in_subquery(chosen_ids())
                .or(Expr::col("artifact_id").eq(selection.artifact)),
        )
        .take();
    let (sql, args) = blocker("dependency", Expr::exists(dependent).or(Expr::exists(copy)))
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
        .build_sqlx(PostgresQueryBuilder);
    let blockers = sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_all(&mut **tx)
        .await?;
    Ok(blockers.into_iter().collect())
}

/// Trusted Projects code only. The result describes one database snapshot,
/// not authority to remove a record, a working file or a storage object.
pub async fn preview(pool: &PgPool, profile: Uuid, target: Removal) -> Result<Preview, Error> {
    let mut tx = snapshot(pool).await?;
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
        &selection.revisions,
        selection.artifact,
    )
    .await?;
    tx.commit().await?;
    Ok(Preview::Impact {
        still_referenced: inventory.totals(|blob| blob.selected && blob.outside_selection)?,
        last_reference: inventory.totals(|blob| blob.selected && !blob.outside_selection)?,
    })
}
