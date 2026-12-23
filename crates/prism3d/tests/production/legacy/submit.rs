use std::collections::HashSet;

use axum::http::HeaderMap;
use serde::{Deserialize, Serialize};
use sqlx::{PgConnection, types::Json};
use uuid::Uuid;

use super::{Action, AppState, AuthenticatedSession, Error, begin};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Source {
    Artifact(Uuid),
    Revision {
        project: Uuid,
        revision: Uuid,
        snapshot: Option<Uuid>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Format {
    Gcode,
    Bgcode,
    #[serde(rename = "sliced_3mf")]
    Sliced3mf,
}

/// Unknown requirements are not evidence of compatibility.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Requirements {
    pub format: Format,
    pub model: Option<String>,
    pub nozzle_microns: Option<std::num::NonZeroU32>,
    pub materials: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct Plate {
    /// Stable request ID, reserved as a pending reference in Projects.
    pub id: Uuid,
    pub source: Source,
    /// Digest of the immutable original resolved by Projects, not a rebuilt export.
    pub original_sha256: [u8; 32],
    pub number: Option<u32>,
    pub copies: i32,
    pub requirements: Requirements,
}

#[derive(PartialEq, sqlx::FromRow)]
struct Selection {
    id: Uuid,
    artifact_id: Option<Uuid>,
    project_id: Option<Uuid>,
    revision_id: Option<Uuid>,
    snapshot_id: Option<Uuid>,
    original_sha256: Option<Vec<u8>>,
    plate_number: Option<i64>,
    copies: i32,
    requirements: Json<Requirements>,
}

fn selections(plates: Vec<Plate>) -> Result<Vec<Selection>, Error> {
    if plates.is_empty() {
        return Err(Error::Invalid);
    }
    let mut seen = HashSet::new();
    let mut rows = Vec::with_capacity(plates.len());
    for plate in plates {
        let packaged = plate.requirements.format == Format::Sliced3mf;
        if plate.copies <= 0
            || plate.number == Some(0)
            || plate.number.is_some() != packaged
            || !seen.insert((plate.source, plate.number))
        {
            return Err(Error::Invalid);
        }
        let (artifact_id, project_id, revision_id, snapshot_id) = match plate.source {
            Source::Artifact(id) => (Some(id), None, None, None),
            Source::Revision {
                project,
                revision,
                snapshot,
            } => (None, Some(project), Some(revision), snapshot),
        };
        rows.push(Selection {
            id: plate.id,
            artifact_id,
            project_id,
            revision_id,
            snapshot_id,
            original_sha256: Some(plate.original_sha256.to_vec()),
            plate_number: plate.number.map(i64::from),
            copies: plate.copies,
            requirements: Json(plate.requirements),
        });
    }
    Ok(rows)
}

/// Record a group only after the workflow has checked production rights and
/// acquired every pending hold for `prepared_for`. This is not a browser DTO.
/// A lost receipt must be retried with the same decision key and hold IDs.
pub async fn submit(
    state: &AppState,
    headers: &HeaderMap,
    prepared_for: Uuid,
    key: Uuid,
    plates: Vec<Plate>,
) -> Result<Uuid, Error> {
    let (mut tx, caller) = begin(state, headers, Action::Submit).await?;
    if caller.profile_id != prepared_for {
        return Err(Error::Forbidden);
    }
    let id = record(&mut tx, &caller, key, plates).await?;
    tx.commit().await?;
    Ok(id)
}

pub(super) async fn record(
    db: &mut PgConnection,
    caller: &AuthenticatedSession,
    key: Uuid,
    plates: Vec<Plate>,
) -> Result<Uuid, Error> {
    let rows = selections(plates)?;
    let created: Option<Uuid> = sqlx::query_scalar(
        "insert into production_submissions (submitter,grant_version,submission_key)
         values ($1,$2,$3) on conflict (submitter,submission_key) do nothing returning id",
    )
    .bind(caller.profile_id)
    .bind(caller.version)
    .bind(key)
    .fetch_optional(&mut *db)
    .await?;
    if let Some(id) = created {
        for row in rows {
            row.save(db, id).await?;
        }
        Ok(id)
    } else {
        replay(db, caller.profile_id, key, rows).await
    }
}

impl Selection {
    async fn save(self, db: &mut PgConnection, group: Uuid) -> Result<(), Error> {
        let saved = sqlx::query(
            "insert into production_requests
             (id,submission_id,artifact_id,project_id,revision_id,snapshot_id,plate_number,copies,requirements,original_sha256)
             values ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10) on conflict (id) do nothing",
        )
        .bind(self.id)
        .bind(group)
        .bind(self.artifact_id)
        .bind(self.project_id)
        .bind(self.revision_id)
        .bind(self.snapshot_id)
        .bind(self.plate_number)
        .bind(self.copies)
        .bind(self.requirements)
        .bind(self.original_sha256)
        .execute(db)
        .await?;
        if saved.rows_affected() == 0 {
            return Err(Error::Conflict);
        }
        Ok(())
    }
}

async fn replay(
    db: &mut PgConnection,
    profile: Uuid,
    key: Uuid,
    mut rows: Vec<Selection>,
) -> Result<Uuid, Error> {
    let id = sqlx::query_scalar(
        "select id from production_submissions where submitter=$1 and submission_key=$2",
    )
    .bind(profile)
    .bind(key)
    .fetch_one(&mut *db)
    .await?;
    let original = sqlx::query_as::<_, Selection>(
        "select id,artifact_id,project_id,revision_id,snapshot_id,plate_number,copies,requirements,original_sha256
         from production_requests where submission_id=$1 order by position",
    )
    .bind(id)
    .fetch_all(db)
    .await?;
    // Pre-0054 submissions never recorded a digest. Compare exactly the
    // fields they did record, without backfilling from an untrusted retry.
    for (retry, saved) in rows.iter_mut().zip(&original) {
        if saved.original_sha256.is_none() {
            retry.original_sha256 = None;
        }
    }
    if rows != original {
        return Err(Error::Conflict);
    }
    Ok(id)
}
