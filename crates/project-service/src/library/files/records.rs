use axum::http::StatusCode;
use serde::Serialize;
use sqlx::types::Json;
use sqlx::{PgPool, PgTransaction};
use uuid::Uuid;

use super::{ApiError, Save, Saved, extension, kind, store};

#[derive(sqlx::FromRow, Serialize)]
pub(super) struct FileHistory {
    id: Uuid,
    file_name: String,
    kind: String,
    revisions: Json<Vec<serde_json::Value>>,
}

// Do not include manifests, bucket keys or the contents of any file.
pub(super) async fn history(
    pool: &PgPool,
    profile: Uuid,
    project: Uuid,
) -> Result<Vec<FileHistory>, sqlx::Error> {
    sqlx::query_as(
        "select f.id, f.file_name, f.kind,
            jsonb_agg(jsonb_build_object(
                'id', r.id, 'parent_revision_id', r.parent_revision_id,
                'file_name', coalesce(r.original->>'file_name', f.file_name),
                'size', r.original->'size', 'sha256', r.original->'sha256',
                'saved_at', r.saved_at, 'saved_by', r.saved_by, 'origin', r.origin
            ) order by r.revision_number) as revisions
         from project_members member
         join project_files f on f.project_id = member.project_id
         join project_file_revisions r on r.file_id = f.id
         where member.profile_id = $1 and member.project_id = $2
         group by f.id order by min(r.saved_at), f.id",
    )
    .bind(profile)
    .bind(project)
    .fetch_all(pool)
    .await
}

impl Save {
    pub(super) async fn replay(
        &self,
        tx: &mut PgTransaction<'_>,
    ) -> Result<Option<Saved>, ApiError> {
        let existing: Option<(Uuid, Uuid, bool)> = sqlx::query_as(
            "select r.file_id, r.id, f.project_id = $3
                and r.parent_revision_id is not distinct from $4
                and r.original = $5 as matches
             from project_file_revisions r join project_files f on f.id = r.file_id
             join project_members m on m.project_id = f.project_id and m.profile_id = r.saved_by
             where r.saved_by=$1 and r.save_id=$2 and m.access='write'",
        )
        .bind(self.profile)
        .bind(self.save_id)
        .bind(self.project)
        .bind(self.parent)
        .bind(Json(&self.file.original))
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

    pub(super) async fn check_parent(
        &self,
        tx: &mut PgTransaction<'_>,
    ) -> Result<Option<Uuid>, ApiError> {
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

    async fn new_file(&self, tx: &mut PgTransaction<'_>) -> Result<Uuid, sqlx::Error> {
        let name = &self.file.original.file_name;
        sqlx::query_scalar(
            "insert into project_files (id, project_id, file_name, kind)
             values (gen_random_uuid(), $1, $2, $3) returning id",
        )
        .bind(self.project)
        .bind(name)
        .bind(kind(name))
        .fetch_one(&mut **tx)
        .await
    }

    pub(super) async fn publish(&self, tx: &mut PgTransaction<'_>) -> Result<Saved, ApiError> {
        let file_id = match self.check_parent(tx).await? {
            Some(id) => id,
            None => self.new_file(tx).await?,
        };
        let manifest = self.file.parts.as_ref().map(|p| p.manifest());
        let digest = manifest
            .map(store::manifest_digest)
            .transpose()
            .map_err(|_| ApiError::internal("hash manifest"))?;
        // The project lock serializes numbering, not ancestry. Saving from an
        // earlier parent creates a sibling, never a replacement for its child.
        let origin = if self.parent.is_some() {
            "parent"
        } else {
            "local_upload"
        };
        let saved = sqlx::query_as(
            "insert into project_file_revisions
             (id, file_id, revision_number, parent_revision_id, saved_by, saved_at,
              origin, save_id, original, manifest, manifest_sha256)
             values (gen_random_uuid(), $1,
                (select coalesce(max(revision_number),0)+1 from project_file_revisions where file_id=$1),
                $2, $3, clock_timestamp(), $4, $5, $6, $7, $8)
             on conflict (saved_by, save_id) do nothing
             returning id as revision_id, file_id"
        )
        .bind(file_id)
        .bind(self.parent)
        .bind(self.profile)
        .bind(origin)
        .bind(self.save_id)
        .bind(Json(&self.file.original))
        .bind(manifest.map(Json))
        .bind(digest.as_ref().map(|hash| hash.as_slice()))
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
