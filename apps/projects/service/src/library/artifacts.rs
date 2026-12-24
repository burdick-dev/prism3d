//! A deliberate device upload, independent of Library membership and print jobs.
mod inspect;
pub(super) mod lifecycle;
pub(in crate::library) mod protected_input;
mod records;
pub(super) mod staging;

use std::fs::File;

use axum::Json;
use axum::extract::multipart::MultipartRejection;
use axum::extract::rejection::PathRejection;
use axum::extract::{Multipart, Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use tokio::time::timeout;
use uuid::Uuid;

use super::original::{Original, StagedFile, StagedOriginal};
use super::{
    ApiError, Library, Profile, cleanup, download, files, intake, settings, upload, with_codec,
};
use crate::database::{Engine, Transaction};
use records::Artifact;

struct Selection {
    upload_id: Uuid,
    location_id: Uuid,
    name: String,
    file: File,
}

async fn receive(mut body: Multipart) -> Result<Selection, ApiError> {
    let mut upload_id = None;
    let mut location_id = None;
    let mut file = None;
    while let Some(field) = body.next_field().await.map_err(upload::multipart_failed)? {
        match (field.name(), field.file_name()) {
            (Some("file"), Some(name)) if file.is_none() => {
                let name = files::file_name(name)?;
                file = Some((name, upload::Scratch::default().spool(field).await?));
            }
            (Some("upload_id"), None) if upload_id.is_none() => upload_id = Some(id(field).await?),
            (Some("location_id"), None) if location_id.is_none() => {
                location_id = Some(id(field).await?);
            }
            _ => return Err(ApiError::invalid("Unexpected or repeated artifact field.")),
        }
    }
    let (name, file) = file.ok_or_else(|| ApiError::invalid("Choose one sliced file."))?;
    Ok(Selection {
        upload_id: upload_id.ok_or_else(|| ApiError::invalid("An upload ID is required."))?,
        location_id: location_id.ok_or_else(|| ApiError::invalid("Choose a storage location."))?,
        name,
        file,
    })
}

async fn id(field: axum::extract::multipart::Field<'_>) -> Result<Uuid, ApiError> {
    Uuid::parse_str(&upload::read_text(field).await?)
        .map_err(|_parse_error| ApiError::invalid("Expected a valid UUID."))
}

pub(super) async fn upload(
    State(state): State<Library>,
    profile: Profile,
    headers: HeaderMap,
    body: Result<Multipart, MultipartRejection>,
) -> Result<(StatusCode, Json<Artifact>), ApiError> {
    intake::require_local(&headers, profile)?;
    let lease = state.begin_transfer()?;
    let body =
        body.map_err(|_rejection| ApiError(StatusCode::BAD_REQUEST, "Send a multipart upload."))?;
    let selection = timeout(upload::UPLOAD_TIMEOUT, receive(body))
        .await
        .map_err(|_elapsed| ApiError(StatusCode::REQUEST_TIMEOUT, "Upload timed out."))??;
    let receipt = records::Receipt {
        profile_id: profile.0,
        upload_id: selection.upload_id,
        location_id: selection.location_id,
    };
    let raw = with_codec(lease.clone(), move || {
        StagedOriginal::capture(selection.file, selection.name)
    })
    .await?;
    if let Some(saved) = receipt.replay(&state.pool, &raw.original).await? {
        return Ok((StatusCode::OK, Json(saved)));
    }
    let limits = state.limits;
    let (file, plates) = with_codec(lease.clone(), move || {
        let mut file = raw.validate(limits)?;
        let plates = inspect::plates(&mut file)?;
        Ok((file, plates))
    })
    .await?;

    publish(&state, receipt, &file, &plates, &lease).await
}

async fn publish(
    state: &Library,
    receipt: records::Receipt,
    file: &StagedFile,
    plates: &[inspect::Plate],
    lease: &super::Lease,
) -> Result<(StatusCode, Json<Artifact>), ApiError> {
    let _receipt = state
        .pool
        .artifact_upload(receipt.profile_id, receipt.upload_id)
        .await;
    let leftovers = cleanup::expect(&state.pool, receipt.location_id, [file]).await?;
    let mut tx = state.pool.begin().await?;
    settings::reserve(&mut tx, receipt.location_id).await?;

    let deferred_claim = tx.engine() == Engine::Sqlite && state.managed_storage.is_some();
    let claimed = if deferred_claim {
        // Managed Storage journals its writes independently. Keep the location
        // pinned, but recheck the receipt and insert only after that I/O ends.
        if let Some(saved) = receipt.replay(&mut tx, &file.original).await? {
            return Ok((StatusCode::OK, Json(saved)));
        }
        None
    } else {
        // The receipt's unique key makes a racing retry wait for commit or
        // rollback. Neither metadata nor a download is visible early.
        let Some(saved) = receipt.claim(&mut tx, file, plates).await? else {
            return replay_claim(&mut tx, &receipt, &file.original).await;
        };
        Some(saved)
    };
    let backend = settings::backend(&mut tx, state, receipt.location_id).await?;
    let write = async {
        timeout(file.storage_deadline(&backend), file.store(&backend, lease))
            .await
            .map_err(|_elapsed| ApiError::storage("time out storing artifact"))?
    };
    let saved = match claimed {
        Some(saved) => {
            write.await?;
            saved
        }
        None => {
            tx.during_io(write).await?;
            settings::reserve(&mut tx, receipt.location_id).await?;
            let Some(saved) = receipt.claim(&mut tx, file, plates).await? else {
                return replay_claim(&mut tx, &receipt, &file.original).await;
            };
            saved
        }
    };
    cleanup::stored(&mut tx, leftovers).await?;
    backend.confirm_binding().await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(saved)))
}

async fn replay_claim(
    tx: &mut Transaction<'_>,
    receipt: &records::Receipt,
    original: &Original,
) -> Result<(StatusCode, Json<Artifact>), ApiError> {
    let existing = receipt
        .replay(tx, original)
        .await?
        .ok_or_else(|| ApiError::internal("recover artifact receipt"))?;
    Ok((StatusCode::OK, Json(existing)))
}

type ArtifactPath = Result<Path<Uuid>, PathRejection>;

pub(super) async fn detail(
    State(state): State<Library>,
    profile: Profile,
    path: ArtifactPath,
) -> Result<Json<Artifact>, ApiError> {
    let Path(id) = path.map_err(|_rejection| ApiError::not_found())?;
    records::get(&state.pool, profile.0, id).await.map(Json)
}

pub(super) async fn original(
    State(state): State<Library>,
    profile: Profile,
    path: ArtifactPath,
) -> Result<Response, ApiError> {
    let Path(id) = path.map_err(|_rejection| ApiError::not_found())?;
    let lease = state.begin_transfer()?;
    let artifact = records::get(&state.pool, profile.0, id).await?;
    serve(&state, artifact, lease).await
}

async fn serve(
    state: &Library,
    artifact: Artifact,
    lease: super::Lease,
) -> Result<Response, ApiError> {
    let backend = settings::reader(state, artifact.location_id).await?;
    let original = artifact.original.0;
    let name = original.file_name.clone();
    let (file, length) = super::original::download(original, &backend, &lease).await?;
    Ok(download::serve_file(
        file,
        length,
        &name,
        artifact.kind == "sliced_3mf",
        lease,
    ))
}
