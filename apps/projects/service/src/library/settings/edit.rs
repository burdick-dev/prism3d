use axum::extract::State;
use axum::extract::rejection::JsonRejection;
use axum::http::StatusCode;
use axum::{Extension, Json};
use sea_query::{Expr, ExprTrait, PostgresQueryBuilder, Query};
use sea_query_sqlx::SqlxBinder;
use serde::Deserialize;
use sqlx::{AssertSqlSafe, PgTransaction};
use uuid::Uuid;

use super::store::{LOCATIONS, Registry};
use super::vault::CredentialPair;
use super::{ApiError, Backend, Bucket, Destination, Library, Profile, Settings, conflict, store};

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub(in crate::library) enum Update {
    AddS3 {
        revision: Uuid,
        name: String,
        #[serde(deserialize_with = "Deserialize::deserialize")]
        endpoint: Option<String>,
        bucket: String,
        region: String,
        access_key_id: String,
        secret_access_key: String,
    },
    AddFilesystem {
        revision: Uuid,
        name: String,
        root: String,
    },
    Rotate {
        revision: Uuid,
        id: Uuid,
        access_key_id: String,
        secret_access_key: String,
    },
    Rename {
        revision: Uuid,
        id: Uuid,
        name: String,
    },
    MakeDefault {
        revision: Uuid,
        id: Uuid,
    },
    Remove {
        revision: Uuid,
        id: Uuid,
    },
}

impl Update {
    pub(super) fn revision(&self) -> Uuid {
        match self {
            Self::AddS3 { revision, .. }
            | Self::AddFilesystem { revision, .. }
            | Self::Rotate { revision, .. }
            | Self::Rename { revision, .. }
            | Self::MakeDefault { revision, .. }
            | Self::Remove { revision, .. } => *revision,
        }
    }
}

// Validate and probe the requested connection before opening a write transaction.
enum Change {
    S3(String, Destination, Vec<u8>),
    Filesystem(String, String, Uuid),
    Credentials(Uuid, Vec<u8>),
    Name(Uuid, String),
    Default(Uuid),
    Remove(Uuid),
}

pub(in crate::library) async fn put(
    State(state): State<Library>,
    profile: Profile,
    Extension(admission): Extension<super::super::StorageSettingsAdmin>,
    body: Result<Json<Update>, JsonRejection>,
) -> Result<Json<Settings>, ApiError> {
    let Json(update) =
        body.map_err(|error| ApiError(error.status(), "Send valid storage settings JSON."))?;
    if state.managed_storage.is_some() {
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        return super::managed::put(&state, admission, update).await;
        #[cfg(not(any(target_os = "linux", target_os = "macos")))]
        return Err(ApiError::storage("manage enrolled destinations"));
    }
    let _ = admission;
    let registry = store::read(&state.pool).await?;
    if update.revision() != registry.settings.revision {
        return Err(conflict());
    }
    let change = prepare(update, &state, &registry).await?;
    let mut tx = state.pool.begin().await?;
    let mut current = store::lock(&mut tx).await?;
    if current.revision != registry.settings.revision {
        return Err(conflict());
    }
    change.apply(&mut tx, &mut current).await?;
    current.revision = Uuid::new_v4();
    store::replace(&mut tx, &current).await?;
    tx.commit().await?;
    super::get(State(state), profile).await
}

fn name(value: String) -> Result<String, ApiError> {
    let value = value.trim();
    if value.is_empty() || value.chars().count() > 80 || value.chars().any(char::is_control) {
        return Err(ApiError::invalid(
            "Enter a location name of 1–80 characters.",
        ));
    }
    Ok(value.to_owned())
}

async fn prepare(update: Update, state: &Library, registry: &Registry) -> Result<Change, ApiError> {
    match update {
        Update::AddS3 {
            name: label,
            endpoint,
            bucket,
            region,
            access_key_id,
            secret_access_key,
            ..
        } => {
            prepare_s3(
                state,
                registry,
                name(label)?,
                Destination {
                    endpoint,
                    bucket,
                    region,
                },
                CredentialPair {
                    access_key_id,
                    secret_access_key,
                },
            )
            .await
        }
        Update::AddFilesystem {
            name: label, root, ..
        } => tokio::time::timeout(
            super::PROBE_TIMEOUT,
            prepare_folder(state, registry, name(label)?, root),
        )
        .await
        .or(Err(invalid_root()))?,
        Update::Rotate {
            id,
            access_key_id,
            secret_access_key,
            ..
        } => {
            let destination = registry.find(id)?.external().ok_or(ApiError(
                StatusCode::FORBIDDEN,
                "Only saved S3 credentials can be replaced.",
            ))?;
            let credentials = verify_s3(
                state,
                &destination,
                CredentialPair {
                    access_key_id,
                    secret_access_key,
                },
            )
            .await?;
            Ok(Change::Credentials(id, credentials))
        }
        Update::Rename {
            id, name: label, ..
        } => {
            registry.find(id)?;
            Ok(Change::Name(id, name(label)?))
        }
        Update::MakeDefault { id, .. } => {
            if !registry.find(id)?.available(state).await {
                return Err(ApiError::invalid("Choose an available storage location."));
            }
            Ok(Change::Default(id))
        }
        Update::Remove { id, .. } => {
            registry.find(id)?;
            Ok(Change::Remove(id))
        }
    }
}

async fn prepare_s3(
    state: &Library,
    registry: &Registry,
    label: String,
    destination: Destination,
    pair: CredentialPair,
) -> Result<Change, ApiError> {
    let destination = destination.normalized().ok_or_else(|| {
        ApiError::invalid("Enter a valid S3 endpoint origin, bucket, and region.")
    })?;
    if registry
        .locations
        .iter()
        .any(|location| location.external().as_ref() == Some(&destination))
    {
        return Err(ApiError::invalid("This bucket is already registered."));
    }
    let credentials = verify_s3(state, &destination, pair).await?;
    Ok(Change::S3(label, destination, credentials))
}

fn invalid_root() -> ApiError {
    ApiError::invalid("Choose an available, writable server folder dedicated to this Library.")
}

async fn prepare_folder(
    state: &Library,
    registry: &Registry,
    label: String,
    root: String,
) -> Result<Change, ApiError> {
    let path = state.storage_roots.get(&root).ok_or_else(invalid_root)?;
    if registry
        .locations
        .iter()
        .any(|location| location.root.as_ref() == Some(&root))
    {
        return Err(invalid_root());
    }
    let id = Backend::filesystem_id(path)
        .await
        .map_err(|_unusable| invalid_root())?;
    let backend = Backend::filesystem(path, id, true)
        .await
        .map_err(|_unusable| invalid_root())?;
    if !backend.available().await {
        return Err(invalid_root());
    }
    Ok(Change::Filesystem(label, root, id))
}

async fn verify_s3(
    state: &Library,
    destination: &Destination,
    pair: CredentialPair,
) -> Result<Vec<u8>, ApiError> {
    let key = state.storage_key.as_ref().ok_or(ApiError(
        StatusCode::FORBIDDEN,
        "Project storage settings need an encryption key on the server.",
    ))?;
    if !pair.valid() {
        return Err(ApiError::invalid("Enter an S3 access key and secret key."));
    }
    let credentials = key
        .seal(destination, &pair)
        .ok_or_else(|| ApiError::internal("encrypt storage settings credentials"))?;
    if !Bucket::new(
        destination,
        pair.access_key_id,
        pair.secret_access_key,
        "external",
    )
    .head()
    .await
    {
        return Err(ApiError::invalid(
            "Could not verify the S3 bucket. Check the endpoint, bucket, region, and credentials.",
        ));
    }
    Ok(credentials)
}

fn unique(error: sqlx::Error) -> ApiError {
    if error
        .as_database_error()
        .is_some_and(|e| e.is_unique_violation())
    {
        ApiError::invalid("Location names and destinations must be unique.")
    } else {
        error.into()
    }
}

impl Change {
    async fn apply(
        self,
        tx: &mut PgTransaction<'_>,
        current: &mut store::Snapshot,
    ) -> Result<(), ApiError> {
        match self {
            Self::S3(name, destination, credentials) => {
                let digest = destination.id("external");
                let (sql, args) = Query::insert()
                    .into_table(LOCATIONS)
                    .columns([
                        "name",
                        "kind",
                        "endpoint",
                        "bucket",
                        "region",
                        "credentials",
                        "bound_destination",
                    ])
                    .values_panic([
                        Expr::val(name),
                        Expr::val("external"),
                        Expr::val(destination.endpoint),
                        Expr::val(destination.bucket),
                        Expr::val(destination.region),
                        Expr::val(credentials),
                        Expr::val(digest.as_slice()),
                    ])
                    .returning_col("id")
                    .build_sqlx(PostgresQueryBuilder);
                let id = sqlx::query_scalar_with(AssertSqlSafe(sql), args)
                    .fetch_one(&mut **tx)
                    .await
                    .map_err(unique)?;
                current.default_id.get_or_insert(id);
            }
            Self::Filesystem(name, root, identity) => {
                let (sql, args) = Query::insert()
                    .into_table(LOCATIONS)
                    .columns(["name", "kind", "root", "root_id"])
                    .values_panic([
                        Expr::val(name),
                        Expr::val("filesystem"),
                        Expr::val(root),
                        Expr::val(identity),
                    ])
                    .returning_col("id")
                    .build_sqlx(PostgresQueryBuilder);
                let id = sqlx::query_scalar_with(AssertSqlSafe(sql), args)
                    .fetch_one(&mut **tx)
                    .await
                    .map_err(unique)?;
                current.default_id.get_or_insert(id);
            }
            Self::Credentials(id, credentials) => {
                let (sql, args) = Query::update()
                    .table(LOCATIONS)
                    .value("credentials", credentials)
                    .and_where(Expr::col("id").eq(id))
                    .build_sqlx(PostgresQueryBuilder);
                sqlx::query_with(AssertSqlSafe(sql), args)
                    .execute(&mut **tx)
                    .await?;
            }
            Self::Name(id, name) => {
                let (sql, args) = Query::update()
                    .table(LOCATIONS)
                    .value("name", name)
                    .and_where(Expr::col("id").eq(id))
                    .build_sqlx(PostgresQueryBuilder);
                sqlx::query_with(AssertSqlSafe(sql), args)
                    .execute(&mut **tx)
                    .await
                    .map_err(unique)?;
            }
            Self::Default(id) => current.default_id = Some(id),
            Self::Remove(id) => store::remove(tx, id).await?,
        }
        Ok(())
    }
}
