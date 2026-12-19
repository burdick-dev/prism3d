//! Project, model and first-file creation shared by uploads and revision starts.
use sqlx::{PgTransaction, types::Json};
use uuid::Uuid;

use super::{Discovery, Embedded};
use crate::library::{ApiError, files, models};

pub(in crate::library) async fn create_private(
    tx: &mut PgTransaction<'_>,
    profile: Uuid,
    title: &str,
    location: Uuid,
) -> Result<(Uuid, Uuid), sqlx::Error> {
    let (id, binding) = sqlx::query_as(
        "insert into projects (id,title,location_id) values (gen_random_uuid(),$1,$2)
         returning id, location_revision",
    )
    .bind(title)
    .bind(location)
    .fetch_one(&mut **tx)
    .await?;
    sqlx::query(
        "insert into project_members (project_id,profile_id,access) values ($1,$2,'write')",
    )
    .bind(id)
    .bind(profile)
    .execute(&mut **tx)
    .await?;
    Ok((id, binding))
}

pub(in crate::library) async fn initial_file(
    tx: &mut PgTransaction<'_>,
    project: Uuid,
    model_name: &str,
    name: &str,
) -> Result<(Uuid, Uuid), ApiError> {
    let model = models::insert(tx, project, model_name).await?;
    let file = sqlx::query_scalar(
        "insert into project_files (id,project_id,model_id,kind,file_name)
         values (gen_random_uuid(),$1,$2,$3,$4) returning id",
    )
    .bind(project)
    .bind(model.id)
    .bind(files::kind(name))
    .bind(name)
    .fetch_one(&mut **tx)
    .await?;
    Ok((model.id, file))
}

// Exactly one anchor per new project. Adding a model never changes it.
pub(in crate::library) async fn anchor(
    tx: &mut PgTransaction<'_>,
    profile: Uuid,
    import_id: Uuid,
    revision: Uuid,
    intent: Option<&[u8]>,
    presentation: Option<(&Embedded, Option<&Discovery>)>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "insert into project_imports (profile_id,import_id,revision_id,intent_sha256)
         values ($1,$2,$3,$4)",
    )
    .bind(profile)
    .bind(import_id)
    .bind(revision)
    .bind(intent)
    .execute(&mut **tx)
    .await?;
    if let Some((embedded, discovery)) = presentation {
        sqlx::query(
            "insert into project_revision_presentations (revision_id,embedded,discovery)
             values ($1,$2,$3)",
        )
        .bind(revision)
        .bind(Json(embedded))
        .bind(discovery.map(Json))
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}
