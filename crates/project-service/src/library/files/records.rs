use axum::http::StatusCode;
use serde::Serialize;
use sqlx::types::Json;
use sqlx::{PgPool, PgTransaction};
use uuid::Uuid;

use super::{ApiError, History, Save, Saved, Source, extension, kind, models, store};
use crate::library::credit;
use crate::library::policies::{Layers, Revision};

#[derive(sqlx::FromRow, Serialize)]
pub(super) struct FileHistory {
    id: Uuid,
    model_id: Option<Uuid>,
    file_name: String,
    kind: String,
    revisions: Json<Vec<Revision>>,
}

// Do not include manifests, bucket keys or the contents of any file.
pub(super) async fn history(
    pool: &PgPool,
    profile: Uuid,
    project: Uuid,
) -> Result<History, ApiError> {
    // A concurrent reassignment must not leave a file referencing a model
    // missing from the returned list. Read both in the same snapshot.
    let mut tx = pool.begin().await?;
    sqlx::query("set transaction isolation level repeatable read, read only")
        .execute(&mut *tx)
        .await?;
    let mut files: Vec<FileHistory> = sqlx::query_as(
        "select f.id, f.model_id, f.file_name, f.kind,
            jsonb_agg(jsonb_build_object(
                'id', r.id, 'parent_revision_id', r.parent_revision_id,
                'derivation', lineage.derivation, 'attribution', a.attribution,
                'file_name', coalesce(r.original->>'file_name', f.file_name),
                'size', r.original->'size', 'sha256', r.original->'sha256',
                'automatic', r.captured_by is not null, 'pinned', r.pinned,
                'age_us', (extract(epoch from now()-r.saved_at)*1000000)::bigint,
                'day', to_char(r.saved_at at time zone 'UTC','YYYYMMDD')::integer,
                'saved_at', r.saved_at, 'saved_by', r.saved_by, 'origin', r.origin
            ) || case when r.saved_by=$1 and r.source_artifact_id is not null then
                jsonb_build_object('source_artifact_id',r.source_artifact_id)
                when source_member.profile_id is null then '{}'::jsonb else
                jsonb_build_object('source_revision', jsonb_build_object(
                    'project_id', source_member.project_id, 'revision_id', r.source_revision_id))
                end order by r.revision_number) as revisions
         from project_members member
         join project_files f on f.project_id = member.project_id
         join project_file_revisions r on r.file_id = f.id
         left join project_revision_lineage lineage on lineage.revision_id = r.id
         left join project_revision_credits a on a.revision_id=r.id
         left join project_file_revisions source on source.id=r.source_revision_id
         left join project_files source_file on source_file.id=source.file_id
         left join project_members source_member
            on source_member.project_id=source_file.project_id and source_member.profile_id=$1
         where member.profile_id = $1 and member.project_id = $2
         group by f.id order by min(r.saved_at), f.id",
    )
    .bind(profile)
    .bind(project)
    .fetch_all(&mut *tx)
    .await?;
    if files.is_empty() {
        return Err(ApiError::not_found());
    }
    // Reassignment and renaming change the path even when revision IDs
    // stay the same. Pair this snapshot with only its own publication.
    let generation = sqlx::query_scalar("select working_generation from projects where id=$1")
        .bind(project)
        .fetch_one(&mut *tx)
        .await?;
    let rules = Layers::project(&mut tx, project).await?;
    let protected = sqlx::query_scalar(
        "select input_revision_id from project_revision_inputs where project_id=$1
         union select r.id from project_files f join project_file_revisions r on r.file_id=f.id
            where f.project_id=$1 and exists (
                select from project_file_revisions copy where copy.source_revision_id=r.id)
         union select revision_id from project_snapshot_entries where project_id=$1",
    )
    .bind(project)
    .fetch_all(&mut *tx)
    .await?
    .into_iter()
    .collect();
    for file in &mut files {
        rules
            .rule(&file.kind)
            .annotate(&mut file.revisions, &protected);
    }
    let models = sqlx::query_as(
        "select id, name from project_models where project_id = $1 order by lower(name), id",
    )
    .bind(project)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(History {
        generation,
        models,
        files,
    })
}

impl Save<'_> {
    pub(super) async fn replay(
        &self,
        tx: &mut PgTransaction<'_>,
    ) -> Result<Option<Saved>, ApiError> {
        let Source::Upload(save_id) = self.source else {
            return Ok(None);
        };
        let existing: Option<(Uuid, Uuid, bool)> = sqlx::query_as(
            "select r.file_id, r.id, f.project_id = $3
                and r.parent_revision_id is not distinct from $4
                and r.original = $5 and r.source_artifact_id is null
                and r.save_model_id is not distinct from $6
                and lineage.derivation is not distinct from $7
                and r.source_url is not distinct from $8 as matches
             from project_file_revisions r join project_files f on f.id = r.file_id
             left join project_revision_lineage lineage on lineage.revision_id = r.id and lineage.on_save
             join project_members m on m.project_id = f.project_id and m.profile_id = r.saved_by
             where r.saved_by=$1 and r.save_id=$2 and m.access='write'",
        )
        .bind(self.profile)
        .bind(save_id)
        .bind(self.project)
        .bind(self.parent)
        .bind(Json(&self.file.original))
        .bind(self.model)
        .bind(self.derivation.as_ref().map(Json))
        .bind(&self.source_url)
        .fetch_optional(&mut **tx)
        .await?;
        match existing {
            Some((file_id, revision_id, true)) => Ok(Some(Saved {
                file_id,
                revision_id,
            })),
            Some(_) => Err(save_conflict()),
            None => Ok(None),
        }
    }

    async fn check_parent(&self, tx: &mut PgTransaction<'_>) -> Result<Option<Uuid>, ApiError> {
        let Some(parent) = self.parent else {
            return Ok(None);
        };
        let (id, name): (Uuid, String) = sqlx::query_as(
            "select f.id, coalesce(r.original->>'file_name', f.file_name)
             from project_files f join project_file_revisions r on r.file_id=f.id
             where f.project_id=$1 and r.id=$2",
        )
        .bind(self.project)
        .bind(parent)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or_else(ApiError::not_found)?;
        if extension(&name) != extension(&self.file.original.file_name) {
            return Err(ApiError::invalid(
                "Keep the same file extension or add a separate file.",
            ));
        }
        Ok(Some(id))
    }

    pub(in crate::library) async fn check_targets(
        &self,
        tx: &mut PgTransaction<'_>,
    ) -> Result<Option<Uuid>, ApiError> {
        let file = self.check_parent(tx).await?;
        if let Some(model) = self.model {
            if file.is_some() {
                return Err(ApiError::invalid("Revisions keep their file's model."));
            }
            models::require(tx, self.project, model).await?;
        }
        if let Some(inputs) = &self.derivation {
            inputs.check_sources(tx, self.project, file).await?;
        }
        Ok(file)
    }

    async fn new_file(&self, tx: &mut PgTransaction<'_>) -> Result<Uuid, sqlx::Error> {
        let name = &self.file.original.file_name;
        sqlx::query_scalar(
            "insert into project_files (id, project_id, file_name, kind, model_id)
             values (gen_random_uuid(), $1, $2, $3, $4) returning id",
        )
        .bind(self.project)
        .bind(name)
        .bind(match self.source {
            Source::Artifact(_) => "sliced",
            _ => kind(name),
        })
        .bind(self.model)
        .fetch_one(&mut **tx)
        .await
    }

    /// A browser edit gets a distinct working path. Only an external review
    /// can adopt the editable copy in place.
    pub(in crate::library) async fn publish_upload(
        &self,
        tx: &mut PgTransaction<'_>,
    ) -> Result<Saved, ApiError> {
        let saved = self.publish(tx).await?;
        if self.parent.is_some() {
            sqlx::query(
                "update project_files set working_path=null where id=$1 and working_path is not null",
            )
            .bind(saved.file_id)
            .execute(&mut **tx)
            .await?;
        }
        Ok(saved)
    }

    pub(super) async fn publish(&self, tx: &mut PgTransaction<'_>) -> Result<Saved, ApiError> {
        let file_id = match self.check_targets(tx).await? {
            Some(id) => id,
            None => self.new_file(tx).await?,
        };
        let saved = self.insert_revision(tx, file_id).await?;
        self.record_credit(tx, saved.revision_id).await?;
        if let Some(inputs) = &self.derivation {
            inputs
                .insert(tx, self.project, self.profile, &saved, true)
                .await?;
        }
        Ok(saved)
    }

    async fn record_credit(
        &self,
        tx: &mut PgTransaction<'_>,
        revision: Uuid,
    ) -> Result<(), ApiError> {
        let method = match self.source {
            // The group records credit with its matching entry.
            Source::Grouped(_) => return Ok(()),
            Source::External { .. } => "working_directory",
            Source::Upload(_) | Source::Artifact(_) => "device",
        };
        credit::record(tx, revision, method, None, self.file.embedded.as_ref()).await
    }

    async fn insert_revision(
        &self,
        tx: &mut PgTransaction<'_>,
        file_id: Uuid,
    ) -> Result<Saved, ApiError> {
        let manifest = self.file.parts.as_ref().map(|p| p.manifest());
        let digest = manifest
            .map(store::manifest_digest)
            .transpose()
            .map_err(|_| ApiError::internal("hash manifest"))?;
        // The project lock serializes numbering, not ancestry. Saving from an
        // earlier parent creates a sibling, never a replacement for its child.
        let (origin, saved_by, save_id, reviewer, captured_by) = match self.source {
            Source::External { automatic: true } => {
                ("external", None, None, None, Some(self.profile))
            }
            Source::External { automatic: false } => {
                ("external", None, None, Some(self.profile), None)
            }
            Source::Artifact(_) => (
                "local_upload",
                Some(self.profile),
                Some(Uuid::new_v4()),
                None,
                None,
            ),
            Source::Upload(id) | Source::Grouped(id) => {
                let origin = self.parent.map_or("local_upload", |_| "parent");
                (origin, Some(self.profile), Some(id), None, None)
            }
        };
        let saved = sqlx::query_as(
            "insert into project_file_revisions
             (id, file_id, revision_number, parent_revision_id, saved_by, saved_at,
              origin, save_id, original, manifest, manifest_sha256, save_model_id,
              reviewed_by, captured_by, source_url, source_artifact_id)
             values (gen_random_uuid(), $1,
                (select coalesce(max(revision_number),0)+1 from project_file_revisions where file_id=$1),
                $2, $3, clock_timestamp(), $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)
             on conflict (saved_by, save_id) do nothing
             returning id as revision_id, file_id"
        )
        .bind(file_id)
        .bind(self.parent)
        .bind(saved_by)
        .bind(origin)
        .bind(save_id)
        .bind(Json(&self.file.original))
        .bind(manifest.map(Json))
        .bind(digest.as_ref().map(|hash| hash.as_slice()))
        .bind(self.model)
        .bind(reviewer)
        .bind(captured_by)
        .bind(&self.source_url)
        .bind(match self.source {
            Source::Artifact(id) => Some(id),
            _ => None,
        })
        .fetch_optional(&mut **tx)
        .await?;
        saved.ok_or_else(save_conflict)
    }
}

fn save_conflict() -> ApiError {
    ApiError(
        StatusCode::CONFLICT,
        "This save ID was already used for a different file or revision.",
    )
}
