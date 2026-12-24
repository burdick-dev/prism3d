//! Project, model and first-file creation shared by uploads and revision starts.
use sea_query::{Expr, Query, Returning};
use uuid::Uuid;

use super::{Discovery, Embedded, json_value};
use crate::database::{Transaction, expressions, query_tx};
use crate::library::{ApiError, files, models};

pub(in crate::library) async fn create_private(
    tx: &mut Transaction<'_>,
    profile: Uuid,
    title: &str,
    location: Uuid,
) -> Result<(Uuid, Uuid), sqlx::Error> {
    let query = Query::insert()
        .into_table("projects")
        .columns(["id", "title", "location_id"])
        .values_panic([
            expressions::uuid(tx.engine()),
            Expr::val(title),
            Expr::val(location),
        ])
        .returning(Returning::new().columns(["id", "location_revision"]))
        .take();
    let (id, binding): (Uuid, Uuid) = query_tx!(tx, query, query_as_with, fetch_one)?;
    let query = Query::insert()
        .into_table("project_members")
        .columns(["project_id", "profile_id", "access"])
        .values_panic([Expr::val(id), Expr::val(profile), Expr::val("write")])
        .take();
    query_tx!(tx, query, query_with, execute)?;
    Ok((id, binding))
}

pub(in crate::library) async fn initial_file(
    tx: &mut Transaction<'_>,
    project: Uuid,
    model_name: &str,
    name: &str,
) -> Result<(Uuid, Uuid), ApiError> {
    let model = models::insert(tx, project, model_name).await?;
    let query = Query::insert()
        .into_table("project_files")
        .columns(["id", "project_id", "model_id", "kind", "file_name"])
        .values_panic([
            expressions::uuid(tx.engine()),
            Expr::val(project),
            Expr::val(model.id),
            Expr::val(files::kind(name)),
            Expr::val(name),
        ])
        .returning_col("id")
        .take();
    let file = query_tx!(tx, query, query_scalar_with, fetch_one)?;
    Ok((model.id, file))
}

// Exactly one anchor per new project. Adding a model never changes it.
pub(in crate::library) async fn anchor(
    tx: &mut Transaction<'_>,
    profile: Uuid,
    import_id: Uuid,
    revision: Uuid,
    intent: Option<&[u8]>,
    presentation: Option<(&Embedded, Option<&Discovery>)>,
) -> Result<(), sqlx::Error> {
    let query = Query::insert()
        .into_table("project_imports")
        .columns(["profile_id", "import_id", "revision_id", "intent_sha256"])
        .values_panic([
            Expr::val(profile),
            Expr::val(import_id),
            Expr::val(revision),
            Expr::val(intent.map(<[u8]>::to_vec)),
        ])
        .take();
    query_tx!(tx, query, query_with, execute)?;
    if let Some((embedded, discovery)) = presentation {
        let query = Query::insert()
            .into_table("project_revision_presentations")
            .columns(["revision_id", "embedded", "discovery"])
            .values_panic([
                Expr::val(revision),
                Expr::val(json_value(Some(embedded))?),
                Expr::val(json_value(discovery)?),
            ])
            .take();
        query_tx!(tx, query, query_with, execute)?;
    }
    Ok(())
}
