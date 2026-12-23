//! New local designs and legacy 3MF listings share a single publication path.
use axum::Json;
use axum::extract::multipart::MultipartRejection;
use axum::extract::rejection::PathRejection;
use axum::extract::{Multipart, Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, PgTransaction};
use uuid::Uuid;

use super::grouped;
use super::original::StagedOriginal;
use super::storage::Backend;
use super::upload::Failure;
use super::{
    ApiError, Import, Lease, Library, Profile, Project, cleanup, settings, store, upload,
    with_codec, working,
};

pub(super) const SCOPE: &str = "X-Prism3D-Import-Scope";
type Body = Result<Multipart, MultipartRejection>;
type Reply = Result<(StatusCode, Json<Project>), Failure>;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Mode {
    Listing,
    OwnDesign,
    Attributed,
}

impl Mode {
    pub(super) fn origin(self) -> &'static str {
        match self {
            Self::Listing => "manual_import",
            Self::OwnDesign => "own_design",
            Self::Attributed => "attributed_import",
        }
    }
}

pub(super) async fn listing(
    State(state): State<Library>,
    profile: Profile,
    headers: HeaderMap,
    body: Body,
) -> Reply {
    upload::require_header(&headers)?;
    if headers.contains_key(SCOPE) {
        check_scope(&headers, profile)?;
    }
    import(state, profile, body, Mode::Listing).await
}

pub(super) async fn local(
    State(state): State<Library>,
    profile: Profile,
    headers: HeaderMap,
    body: Body,
) -> Reply {
    require_local(&headers, profile)?;
    import(state, profile, body, Mode::Attributed).await
}

pub(super) fn require_local(headers: &HeaderMap, profile: Profile) -> Result<(), ApiError> {
    upload::require_header(headers)?;
    check_scope(headers, profile)
}

fn check_scope(headers: &HeaderMap, profile: Profile) -> Result<(), ApiError> {
    // The session supplies ownership. This only guards a stale selection.
    if !headers
        .get_all(SCOPE)
        .iter()
        .eq([profile.0.to_string().as_str()])
    {
        return Err(ApiError(
            StatusCode::PRECONDITION_FAILED,
            "Reload Library for the current profile.",
        ));
    }
    Ok(())
}

pub(super) async fn receipt(
    State(state): State<Library>,
    profile: Profile,
    headers: HeaderMap,
    path: Result<Path<Uuid>, PathRejection>,
) -> Result<Response, ApiError> {
    let Path(id) = path.map_err(|_rejection| ApiError::not_found())?;
    if headers.contains_key(SCOPE) {
        check_scope(&headers, profile)?;
    }
    let mut db = state.pool.acquire().await?;
    let Some(record) = lookup(&mut db, profile.0, id).await? else {
        // Only a confirmed miss for this profile allows a pinned legacy
        // retry. A revoked membership or an unknown route is also a 404.
        return Ok(([(SCOPE, profile.0.to_string())], ApiError::not_found()).into_response());
    };
    if let Some(entries) = record.entries {
        return Ok(Json(grouped::Receipt {
            project_id: record.project_id,
            entries,
        })
        .into_response());
    }
    store::receipt(&mut *db, profile.0, id)
        .await?
        .map(|project| Json(project).into_response())
        .ok_or_else(ApiError::not_found)
}

#[derive(sqlx::FromRow)]
pub(super) struct Record {
    pub project_id: Uuid,
    pub entries: Option<sqlx::types::Json<Vec<grouped::SavedEntry>>>,
    pub intent_sha256: Option<Vec<u8>>,
    accessible: bool,
}

// Resolve the import namespace in one snapshot: a grouped creation has both
// a presentation anchor and a receipt. Never mistake the former for a
// separate single-file import, including during a concurrent commit.
pub(super) async fn lookup(
    db: &mut PgConnection,
    profile: Uuid,
    id: Uuid,
) -> Result<Option<Record>, ApiError> {
    let row: Option<Record> = sqlx::query_as(
        "with receipts as (
            select project_id, entries, intent_sha256 from project_grouped_imports
            where profile_id=$1 and import_id=$2
            union all
            select f.project_id, null, i.intent_sha256 from project_imports i
            join project_file_revisions r on r.id=i.revision_id
            join project_files f on f.id=r.file_id
            where i.profile_id=$1 and i.import_id=$2
         )
         select receipts.*, m.profile_id is not null as accessible from receipts
         left join project_members m on m.project_id=receipts.project_id and m.profile_id=$1
         order by entries is null limit 1",
    )
    .bind(profile)
    .bind(id)
    .fetch_optional(db)
    .await?;
    if row.as_ref().is_some_and(|r| !r.accessible) {
        return Err(ApiError::not_found());
    }
    Ok(row)
}

// Legacy receipts replay by ID, even after the Inbox source disappears.
// Local receipts also bind the original bytes and the reviewed form fields.
async fn replay(
    db: &mut PgConnection,
    profile: Uuid,
    id: Uuid,
    intent: Option<&[u8]>,
) -> Result<Option<Project>, ApiError> {
    let Some(record) = lookup(db, profile, id).await? else {
        return Ok(None);
    };
    if record.entries.is_some() || record.intent_sha256.as_deref() != intent {
        return Err(ApiError(
            StatusCode::CONFLICT,
            "This import ID was used for another selection.",
        ));
    }
    store::receipt(db, profile, id)
        .await?
        .map(Some)
        .ok_or_else(ApiError::not_found)
}

fn fingerprint(upload: &Import, staged: &StagedOriginal) -> Result<[u8; 32], ApiError> {
    // A receipt must survive changes to the presentation and wire structs.
    // The profile and import ID already form the receipt's primary key.
    let bytes = serde_json::to_vec(&(
        match upload.mode {
            Mode::OwnDesign => "own_design:v1",
            _ => "local:v1",
        },
        upload.location_id,
        &upload.title,
        &upload.source_url,
        &upload.creator,
        &upload.license,
        &upload.file_name,
        staged.original.sha256,
    ))
    .map_err(ApiError::internal_cause("encode local import intent"))?;
    Ok(Sha256::digest(bytes).into())
}

async fn import(state: Library, profile: Profile, body: Body, mode: Mode) -> Reply {
    let lease = state.begin_transfer()?;
    let multipart = body.map_err(|_rejection| {
        ApiError(
            StatusCode::BAD_REQUEST,
            "Send the import as multipart form data.",
        )
    })?;
    let (upload, source) = upload::receive(multipart, mode).await?;
    let import_id = upload.import_id;
    if mode == Mode::Listing {
        let mut db = state.pool.acquire().await?;
        if let Some(project) = replay(&mut db, profile.0, import_id, None).await? {
            return Ok((StatusCode::OK, Json(project)));
        }
    }
    let file = source
        .resolve(&state, profile, &upload.file_name)
        .await
        .map_err(Failure::File)?;
    let file_name = upload.file_name.clone();
    let original = with_codec(lease.clone(), move || {
        StagedOriginal::capture(file, file_name)
    })
    .await
    .map_err(Failure::File)?;
    let intent = (mode != Mode::Listing)
        .then(|| fingerprint(&upload, &original))
        .transpose()?;
    publish(
        &state,
        profile,
        lease,
        upload,
        original,
        intent.as_ref().map(|hash| hash.as_slice()),
    )
    .await
}

async fn reserve_destination(
    state: &Library,
    tx: &mut PgTransaction<'_>,
    selected: Option<Uuid>,
) -> Result<(Uuid, Backend), ApiError> {
    let location = match selected {
        Some(id) => id,
        None => settings::default_id(tx).await?,
    };
    settings::reserve(tx, location).await?;
    Ok((location, settings::backend(tx, state, location).await?))
}

async fn publish(
    state: &Library,
    profile: Profile,
    lease: Lease,
    upload: Import,
    original: StagedOriginal,
    intent: Option<&[u8]>,
) -> Reply {
    let import_id = upload.import_id;
    let mut tx = state.pool.begin().await?;
    // A committed local retry no longer depends on the old destination, and
    // changed bytes conflict even if they would not decode as a valid 3MF.
    if intent.is_some()
        && let Some(project) = replay(&mut tx, profile.0, import_id, intent).await?
    {
        return Ok((StatusCode::OK, Json(project)));
    }
    let (location, backend) = reserve_destination(state, &mut tx, upload.location_id).await?;
    let limits = state.limits;
    let staged = with_codec(lease.clone(), move || original.validate(limits))
        .await
        .map_err(Failure::File)?;
    let leftovers = cleanup::expect(&state.pool, location, [&staged]).await?;
    tokio::time::timeout(
        staged.storage_deadline(&backend),
        staged.store(&backend, &lease),
    )
    .await
    .map_err(|_elapsed| ApiError::storage("time out storing project file"))??;
    // Serialize receipt creation only after I/O. The location reservation
    // prevents removal throughout; the current default is irrelevant here.
    settings::lock(&mut tx).await?;
    if let Some(project) = replay(&mut tx, profile.0, import_id, intent).await? {
        tx.rollback().await?;
        return Ok((StatusCode::OK, Json(project)));
    }
    let method = upload.method;
    let input = store::FirstFile {
        upload,
        embedded: staged.embedded.clone(),
        staged: &staged,
        intent,
    };
    let project = store::insert(&mut tx, profile.0, input, location).await?;
    super::credit::record(
        &mut tx,
        project.revision_id,
        method,
        None,
        staged.embedded.as_ref(),
    )
    .await?;
    cleanup::stored(&mut tx, leftovers).await?;
    backend.confirm_binding().await?;
    let incoming = (project.revision_id, staged.content);
    working::commit(state, tx, project.id, Some(lease), Some(incoming)).await?;
    Ok((StatusCode::CREATED, Json(project)))
}
