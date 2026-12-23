//! Read-only impact of a single proposed removal. Cross-profile sharing is
//! private: neither the result nor the underlying inventory is a browser DTO.
use std::collections::BTreeSet;

use sqlx::{PgPool, PgTransaction};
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
                let location = sqlx::query_scalar(
                    "select location_id from project_artifacts where id=$1 and profile_id=$2
                       and location_id is not null",
                )
                .bind(id)
                .bind(profile)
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
    let (location, other_members): (Uuid, bool) = sqlx::query_as(
        "select p.location_id, exists (
             select from project_members where project_id=p.id and profile_id<>$2
         ) from projects p join project_members m on m.project_id=p.id
         where p.id=$1 and m.profile_id=$2 and m.access='write'",
    )
    .bind(project)
    .bind(profile)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or(Error::NotFound)?;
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

/// Trusted Projects code only. The result describes one database snapshot,
/// not authority to remove a record, a working file or a storage object.
pub async fn preview(pool: &PgPool, profile: Uuid, target: Removal) -> Result<Preview, Error> {
    let mut tx = snapshot(pool).await?;
    let selection = target.select(&mut tx, profile).await?;
    let mut blockers: BTreeSet<Blocker> = sqlx::query_scalar(include_str!("blockers.sql"))
        .bind(&selection.revisions)
        .bind(selection.artifact)
        .fetch_all(&mut *tx)
        .await?
        .into_iter()
        .collect();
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
