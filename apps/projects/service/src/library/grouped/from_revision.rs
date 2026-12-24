//! A reviewed, single-entry import with a server-side original. The origin
//! identifies the source, but is neither an edit parent nor an input edge.
mod publish;

use axum::Json;
use axum::extract::{State, rejection::JsonRejection};
use axum::http::{HeaderMap, StatusCode};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::PgTransaction;
use uuid::Uuid;

use super::{ApiError, Lease, Library, Profile, Receipt, Reply, STORAGE_TIMEOUT, StagedFile};
use super::{conflict, copy, intake, plan, private_project, settings, store, working};
use crate::library::{models, transfer};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Source {
    project_id: Uuid,
    revision_id: Uuid,
    location_revision: Uuid,
    generation: i64,
}

#[derive(Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
enum Destination {
    New {
        title: String,
    },
    NewModel {
        project_id: Uuid,
        location_revision: Uuid,
        generation: i64,
        name: String,
    },
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Selection {
    import_id: Uuid,
    source: Source,
    location_id: Uuid,
    destination: Destination,
    #[serde(skip_serializing_if = "Option::is_none")]
    permission: Option<plan::LegacyPermission>,
}

struct Request {
    selection: Selection,
    profile: Uuid,
    intent: [u8; 32],
}

impl Request {
    fn new(mut selection: Selection, profile: Uuid) -> Result<Self, ApiError> {
        match &mut selection.destination {
            Destination::New { title } => *title = plan::valid_title(title)?,
            Destination::NewModel { name, .. } => *name = models::valid_name(name)?,
        }
        let bytes = serde_json::to_vec(&("from-revision:v1", &selection))
            .map_err(ApiError::internal_cause("encode revision start"))?;
        Ok(Self {
            selection,
            profile,
            intent: Sha256::digest(bytes).into(),
        })
    }

    async fn replay(&self, tx: &mut PgTransaction<'_>) -> Result<Option<Receipt>, ApiError> {
        Receipt::replay(tx, self.profile, self.selection.import_id, &self.intent).await
    }

    async fn check(&self, tx: &mut PgTransaction<'_>) -> Result<Uuid, ApiError> {
        let source = &self.selection.source;
        let location = private_project(
            tx,
            self.profile,
            source.project_id,
            source.location_revision,
            source.generation,
        )
        .await?;
        if let Destination::NewModel {
            project_id,
            location_revision,
            generation,
            ..
        } = self.selection.destination
        {
            let destination =
                private_project(tx, self.profile, project_id, location_revision, generation)
                    .await?;
            if destination != self.selection.location_id {
                return Err(conflict());
            }
        }
        Ok(location)
    }

    async fn lock_projects(&self, tx: &mut PgTransaction<'_>) -> Result<(), ApiError> {
        // Opposite-direction copies acquire the same locks in the same order.
        let mut projects = vec![self.selection.source.project_id];
        if let Destination::NewModel { project_id, .. } = self.selection.destination {
            projects.push(project_id);
        }
        projects.sort_unstable();
        projects.dedup();
        for project in projects {
            store::writer_location(&mut **tx, self.profile, project, true).await?;
        }
        Ok(())
    }

    async fn source(&self, tx: &mut PgTransaction<'_>) -> Result<store::Revision, ApiError> {
        let source = &self.selection.source;
        let location = self.check(tx).await?;
        let revision = store::revision(
            &mut **tx,
            self.profile,
            source.project_id,
            source.revision_id,
        )
        .await?
        .ok_or_else(ApiError::not_found)?;
        if revision.location_id != location {
            return Err(conflict());
        }
        self.credit(tx).await?;
        Ok(revision)
    }

    async fn stage(
        &self,
        tx: &mut PgTransaction<'_>,
        state: &Library,
        lease: &Lease,
    ) -> Result<StagedFile, ApiError> {
        let source = transfer::within(STORAGE_TIMEOUT, "load copy source", self.source(tx)).await?;
        let location = self.selection.location_id;
        let staged = copy::stage(tx, state, lease, source, location).await?;
        let backend = transfer::within(STORAGE_TIMEOUT, "recheck copy destination", async {
            self.check(tx).await?;
            settings::backend(tx, state, location).await
        })
        .await?;
        copy::store(tx, state, location, &staged, &backend, lease).await?;
        Ok(staged)
    }
}

pub(super) async fn start(
    State(state): State<Library>,
    profile: Profile,
    headers: HeaderMap,
    body: Result<Json<Selection>, JsonRejection>,
) -> Reply {
    intake::require_local(&headers, profile)?;
    let Json(selection) =
        body.map_err(|_rejection| ApiError::invalid("Check the source and destination."))?;
    let request = Request::new(selection, profile.0)?;
    let mut tx = state.pool.begin().await?;
    if let Some(saved) = request.replay(&mut tx).await? {
        return Ok((StatusCode::OK, Json(saved)));
    }
    let lease = state.begin_transfer()?;
    let result = copy::run(
        state.managed_storage.is_some(),
        "time out copying revision",
        request.stage(&mut tx, &state, &lease),
    )
    .await?;
    // A concurrent retry may have advanced the reviewed generation.
    if result.is_ok() {
        request.lock_projects(&mut tx).await?;
        settings::lock(&mut tx).await?;
    }
    if let Some(saved) = request.replay(&mut tx).await? {
        return Ok((StatusCode::OK, Json(saved)));
    }
    let staged = result?;
    request.check(&mut tx).await?;
    let location = request.selection.location_id;
    let receipt = request.publish(&mut tx, &staged).await?;
    settings::confirm_managed(&state, location).await?;
    let incoming = (receipt.entries[0].revision_id, staged.content);
    working::commit(&state, tx, receipt.project_id, Some(lease), Some(incoming)).await?;
    Ok((StatusCode::CREATED, Json(receipt)))
}
