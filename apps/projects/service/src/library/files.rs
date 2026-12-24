//! Files attached to an existing project. Only a parent revision ID selects
//! an existing file; equal names and equal bytes never imply an edit.

mod lineage;
mod records;

use std::fs::File;

use axum::Json;
use axum::extract::multipart::MultipartRejection;
use axum::extract::rejection::PathRejection;
use axum::extract::{Multipart, Path, State};
use axum::http::{HeaderMap, StatusCode};
use serde::Serialize;
use tokio::time::timeout;
use uuid::Uuid;

use super::original::StagedFile;
use super::{ApiError, Library, cleanup, models, settings, store, upload, with_codec};
use crate::Profile;
use lineage::Derivation;
pub(super) use lineage::record_inputs;

#[derive(Serialize)]
pub(super) struct History {
    generation: i64,
    models: Vec<models::Model>,
    files: Vec<records::FileHistory>,
}

pub(super) async fn list(
    State(state): State<Library>,
    profile: Profile,
    path: Result<Path<Uuid>, PathRejection>,
) -> Result<Json<History>, ApiError> {
    let Path(project) = path.map_err(|_rejection| ApiError::not_found())?;
    records::history(&state.pool, profile.0, project)
        .await
        .map(Json)
}

#[derive(Serialize, sqlx::FromRow)]
pub(super) struct Saved {
    pub(super) file_id: Uuid,
    pub(super) revision_id: Uuid,
}

enum Source {
    Upload(Uuid),
    Grouped(Uuid),
    Artifact(Uuid),
    External { automatic: bool },
}

pub(super) struct Save<'a> {
    project: Uuid,
    profile: Uuid,
    source: Source,
    source_url: Option<String>,
    parent: Option<Uuid>,
    model: Option<Uuid>,
    derivation: Option<Derivation>,
    file: &'a StagedFile,
}

impl<'a> Save<'a> {
    pub(super) fn artifact(
        project: Uuid,
        profile: Uuid,
        file: &'a StagedFile,
        model: Option<Uuid>,
        artifact: Uuid,
    ) -> Self {
        Self {
            project,
            profile,
            file,
            model,
            parent: None,
            source: Source::Artifact(artifact),
            source_url: None,
            derivation: None,
        }
    }

    pub(super) fn grouped(
        project: Uuid,
        profile: Uuid,
        file: &'a StagedFile,
        model: Option<Uuid>,
        parent: Option<Uuid>,
    ) -> Self {
        Self {
            project,
            profile,
            file,
            model,
            parent,
            // The group, not a client-supplied per-file save ID, owns replay.
            source: Source::Grouped(Uuid::new_v4()),
            source_url: None,
            derivation: None,
        }
    }
}

pub(super) async fn save(
    State(state): State<Library>,
    profile: Profile,
    path: Result<Path<Uuid>, PathRejection>,
    headers: HeaderMap,
    multipart: Result<Multipart, MultipartRejection>,
) -> Result<(StatusCode, Json<Saved>), ApiError> {
    upload::require_header(&headers)?;
    let Path(project) = path.map_err(|_rejection| ApiError::not_found())?;
    let binding = store::writer_location(&state.pool, profile.0, project, false).await?;
    let lease = state.begin_transfer()?;
    let multipart = multipart.map_err(|_rejection| {
        ApiError(
            StatusCode::BAD_REQUEST,
            "Send the file as multipart form data.",
        )
    })?;
    let limits = state.limits;
    let input = timeout(upload::UPLOAD_TIMEOUT, receive(multipart))
        .await
        .map_err(|_elapsed| ApiError(StatusCode::REQUEST_TIMEOUT, "File upload timed out."))??;
    let file = with_codec(lease.clone(), move || {
        StagedFile::stage(input.file, input.name, limits)
    })
    .await?;
    let save = Save {
        project,
        profile: profile.0,
        source: Source::Upload(
            input
                .fields
                .save_id
                .ok_or_else(|| ApiError::invalid("A save ID is required."))?,
        ),
        source_url: input.fields.source_url,
        parent: input.fields.parent,
        model: input.fields.model,
        derivation: input.fields.derivation,
        file: &file,
    };
    let mut tx = state.pool.begin().await?;
    if let Some(saved) = save.replay(&mut tx).await? {
        return Ok((StatusCode::OK, Json(saved)));
    }
    save.check_targets(&mut tx).await?;
    settings::reserve(&mut tx, binding.0).await?;
    let backend = settings::backend(&mut tx, &state, binding.0).await?;
    let leftovers = tx
        .during_io(async {
            let leftovers = cleanup::expect(&state.pool, binding.0, [save.file]).await?;
            timeout(
                save.file.storage_deadline(&backend),
                save.file.store(&backend, &lease),
            )
            .await
            .map_err(ApiError::storage_cause("time out storing project file"))??;
            Ok::<_, ApiError>(leftovers)
        })
        .await?;
    // Only hold project and membership locks while publishing. A move or
    // permission change during transfer must not strand a committed revision.
    let current = store::writer_location(&mut tx, profile.0, project, true).await?;
    if let Some(saved) = save.replay(&mut tx).await? {
        return Ok((StatusCode::OK, Json(saved)));
    }
    if current != binding {
        return Err(ApiError(
            StatusCode::CONFLICT,
            "The project moved. Reload it and try again.",
        ));
    }
    let saved = save.publish_upload(&mut tx).await?;
    cleanup::stored(&mut tx, leftovers).await?;
    backend.confirm_binding().await?;
    let incoming = (saved.revision_id, file.content);
    super::working::commit(&state, tx, project, Some(lease), Some(incoming)).await?;
    Ok((StatusCode::CREATED, Json(saved)))
}

pub(super) async fn external(
    tx: &mut crate::database::Transaction<'_>,
    project: Uuid,
    actor: ExternalActor,
    file: StagedFile,
    parent: Option<Uuid>,
    model: Option<Uuid>,
) -> Result<Saved, ApiError> {
    Save {
        project,
        profile: actor.profile,
        source: Source::External {
            automatic: actor.automatic,
        },
        source_url: None,
        file: &file,
        parent,
        model,
        derivation: None,
    }
    .publish(tx)
    .await
}

pub(super) struct ExternalActor {
    pub profile: Uuid,
    pub automatic: bool,
}

struct Input {
    fields: Fields,
    name: String,
    file: File,
}

#[derive(Default)]
struct Fields {
    save_id: Option<Uuid>,
    source_url: Option<String>,
    parent: Option<Uuid>,
    model: Option<Uuid>,
    derivation: Option<Derivation>,
}

impl Fields {
    async fn read(&mut self, field: axum::extract::multipart::Field<'_>) -> Result<(), ApiError> {
        if field.file_name().is_some() {
            return Err(ApiError::invalid("Choose a single file."));
        }
        match field.name() {
            Some("save_id") if self.save_id.is_none() => {
                self.save_id = Some(parse_id(&upload::read_text(field).await?)?);
            }
            Some("source_url") if self.source_url.is_none() => {
                let url = upload::read_text(field).await?;
                super::credit::validate_address(&url)?;
                self.source_url = Some(url);
            }
            Some("parent_revision_id") if self.parent.is_none() => {
                self.parent = Some(parse_id(&upload::read_text(field).await?)?);
            }
            Some("model_id") if self.model.is_none() => {
                self.model = Some(parse_id(&upload::read_text(field).await?)?);
            }
            Some("derivation") if self.derivation.is_none() => {
                self.derivation = Some(Derivation::read(field).await?);
            }
            _ => return Err(ApiError::invalid("Unexpected or repeated file field.")),
        }
        Ok(())
    }
}

async fn receive(mut multipart: Multipart) -> Result<Input, ApiError> {
    let mut fields = Fields::default();
    let mut file = None;
    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(upload::multipart_failed)?
    {
        match field.name() {
            Some("file") if file.is_none() => {
                let name = file_name(field.file_name().unwrap_or_default())?;
                file = Some((name, upload::Scratch::default().spool(field).await?));
            }
            _ => fields.read(field).await?,
        }
    }
    let (name, file) = file.ok_or_else(|| ApiError::invalid("Choose a file."))?;
    Ok(Input { fields, name, file })
}

fn parse_id(value: &str) -> Result<Uuid, ApiError> {
    Uuid::parse_str(value).map_err(|_parse_error| ApiError::invalid("Expected a valid UUID."))
}

pub(super) fn file_name(name: &str) -> Result<String, ApiError> {
    if !upload::safe_name(name) || name.trim_matches('.') != name || name.trim() != name {
        return Err(ApiError::invalid("Choose a file with a valid name."));
    }
    Ok(name.to_owned())
}

pub(super) fn extension(name: &str) -> String {
    name.rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_lowercase())
        .unwrap_or_default()
}

// A display hint, not an assertion that a file is safe to open or print.
pub(super) fn kind(name: &str) -> &'static str {
    match extension(name).as_str() {
        "fcstd" | "f3d" | "scad" | "sldprt" | "sldasm" | "ipt" | "cad" => "source",
        "step" | "stp" | "iges" | "igs" => "exchange",
        "stl" | "obj" | "ply" => "mesh",
        "3mf" => "print",
        "gcode" | "bgcode" => "sliced",
        "pdf" | "txt" | "md" | "csv" => "document",
        "png" | "jpg" | "jpeg" | "svg" | "webp" => "image",
        _ => "other",
    }
}
