//! New local designs and legacy 3MF listings share a single publication path.
use axum::Json;
use axum::extract::multipart::MultipartRejection;
use axum::extract::rejection::PathRejection;
use axum::extract::{Multipart, Path, State};
use axum::http::{HeaderMap, StatusCode};
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, PgTransaction};
use uuid::Uuid;

use super::original::StagedFile;
use super::presentation::Embedded;
use super::upload::Failure;
use super::{
    ApiError, Import, Lease, Library, Profile, Project, STORAGE_TIMEOUT, settings, store, upload,
    with_codec, working,
};

pub(super) const SCOPE: &str = "X-Prism3D-Import-Scope";
type Body = Result<Multipart, MultipartRejection>;
type Reply = Result<(StatusCode, Json<Project>), Failure>;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Mode {
    Listing,
    OwnDesign,
}

impl Mode {
    pub(super) fn origin(self) -> &'static str {
        match self {
            Self::Listing => "manual_import",
            Self::OwnDesign => "own_design",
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
    import(state, profile, body, Mode::Listing).await
}

pub(super) async fn local(
    State(state): State<Library>,
    profile: Profile,
    headers: HeaderMap,
    body: Body,
) -> Reply {
    upload::require_header(&headers)?;
    // The session supplies ownership. This only guards a stale selection.
    if !headers
        .get_all(SCOPE)
        .iter()
        .eq([profile.0.to_string().as_str()])
    {
        return Err(ApiError(
            StatusCode::PRECONDITION_FAILED,
            "Reload Library for the current profile.",
        )
        .into());
    }
    import(state, profile, body, Mode::OwnDesign).await
}

pub(super) async fn receipt(
    State(state): State<Library>,
    profile: Profile,
    path: Result<Path<Uuid>, PathRejection>,
) -> Result<Json<Project>, ApiError> {
    let Path(id) = path.map_err(|_| ApiError::not_found())?;
    store::receipt(&state.pool, profile.0, id)
        .await?
        .map(Json)
        .ok_or_else(ApiError::not_found)
}

// Legacy receipts replay by ID, even after the Inbox source disappears.
// Local receipts also bind the original bytes and the reviewed form fields.
async fn replay(
    db: &mut PgConnection,
    profile: Uuid,
    id: Uuid,
    intent: Option<&[u8]>,
) -> Result<Option<Project>, ApiError> {
    let matches: Option<bool> = sqlx::query_scalar(
        "select intent_sha256 is not distinct from $3
         from project_imports where profile_id=$1 and import_id=$2",
    )
    .bind(profile)
    .bind(id)
    .bind(intent)
    .fetch_optional(&mut *db)
    .await?;
    let Some(matches) = matches else {
        return Ok(None);
    };
    let project = store::receipt(db, profile, id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    if !matches {
        return Err(ApiError(
            StatusCode::CONFLICT,
            "This import ID was used for another selection.",
        ));
    }
    Ok(Some(project))
}

fn fingerprint(upload: &Import, staged: &StagedFile) -> Result<[u8; 32], ApiError> {
    // A receipt must survive changes to the presentation and wire structs.
    // The profile and import ID already form the receipt's primary key.
    let bytes = serde_json::to_vec(&(
        "own_design:v1",
        upload.location_id,
        &upload.title,
        &upload.source_url,
        &upload.creator,
        &upload.license,
        &upload.file_name,
        staged.original.sha256,
    ))
    .map_err(|_| ApiError::internal("encode local import intent"))?;
    Ok(Sha256::digest(bytes).into())
}

async fn import(state: Library, profile: Profile, body: Body, mode: Mode) -> Reply {
    let lease = state.begin_transfer()?;
    let multipart = body.map_err(|_| {
        ApiError(
            StatusCode::BAD_REQUEST,
            "Send the import as multipart form data.",
        )
    })?;
    let limits = state.limits;
    let (upload, source) = upload::receive(multipart, limits, mode).await?;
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
    // Legacy clients may omit the destination. Report an unconfigured
    // Library before attempting to decode their package, as before.
    let mut tx = state.pool.begin().await?;
    let location = match upload.location_id {
        Some(id) => id,
        None => settings::default_id(&mut tx).await?,
    };
    let file_name = upload.file_name.clone();
    let (staged, embedded) = with_codec(lease.clone(), move || {
        let staged = StagedFile::stage(file, file_name, limits)?;
        let embedded = staged
            .parts
            .as_ref()
            .map(|parts| Embedded::from_staged(parts, Some(staged.original.size)));
        Ok((staged, embedded))
    })
    .await
    .map_err(Failure::File)?;
    let prepared = Prepared {
        upload,
        staged,
        embedded,
        location,
    };
    prepared.publish(&state, profile, tx, lease).await
}

struct Prepared {
    upload: Import,
    staged: StagedFile,
    embedded: Option<Embedded>,
    location: Uuid,
}

impl Prepared {
    async fn publish(
        self,
        state: &Library,
        profile: Profile,
        mut tx: PgTransaction<'_>,
        lease: Lease,
    ) -> Reply {
        let Self {
            upload,
            staged,
            embedded,
            location,
        } = self;
        let import_id = upload.import_id;
        let fingerprint = (upload.mode == Mode::OwnDesign)
            .then(|| fingerprint(&upload, &staged))
            .transpose()?;
        let intent = fingerprint.as_ref().map(|hash| hash.as_slice());
        if intent.is_some()
            && let Some(project) = replay(&mut tx, profile.0, import_id, intent).await?
        {
            return Ok((StatusCode::OK, Json(project)));
        }
        settings::reserve(&mut tx, location).await?;
        let backend = settings::backend(&mut tx, state, location).await?;
        tokio::time::timeout(
            STORAGE_TIMEOUT,
            staged.store(&backend, state.limits, &lease),
        )
        .await
        .map_err(|_| ApiError::storage("time out storing project file"))??;
        // Serialize receipt creation only after I/O. The location reservation
        // prevents removal throughout; the current default is irrelevant here.
        settings::lock(&mut tx).await?;
        if let Some(project) = replay(&mut tx, profile.0, import_id, intent).await? {
            tx.rollback().await?;
            return Ok((StatusCode::OK, Json(project)));
        }
        let input = store::FirstFile {
            upload,
            embedded,
            staged: &staged,
            intent,
        };
        let project = store::insert(&mut tx, profile.0, input, location).await?;
        let incoming = (project.revision_id, staged.content);
        working::commit(state, tx, project.id, Some(lease), Some(incoming)).await?;
        Ok((StatusCode::CREATED, Json(project)))
    }
}
