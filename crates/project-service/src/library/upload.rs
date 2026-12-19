use std::collections::HashMap;
use std::fs::File as StdFile;
use std::time::Duration;

use axum::Json;
use axum::extract::Multipart;
use axum::extract::multipart::{Field, MultipartError};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use tokio::fs::File;
use tokio::io::AsyncWriteExt;
use tokio::time::timeout;
use uuid::Uuid;

use super::intake::Mode;
use super::presentation::Discovery;
use super::{ApiError, Import, Library, credential_free_http_url, files, inbox};
use crate::three_mf::{self, Limits};
use crate::{MAX_IMPORT_TEXT_BYTES, Profile};

const MAX_NAME: usize = 255;
pub(super) const UPLOAD_TIMEOUT: Duration = Duration::from_secs(120);

pub(super) enum Source {
    Local(StdFile),
    Inbox { name: String, version: String },
}

/// Field validation and file rejection can both be 422. Only the latter
/// requires another file selection. Never infer that from an error string.
pub(super) enum Failure {
    Request(ApiError),
    File(ApiError),
}

impl From<ApiError> for Failure {
    fn from(error: ApiError) -> Self {
        Self::Request(error)
    }
}

impl From<sqlx::Error> for Failure {
    fn from(error: sqlx::Error) -> Self {
        Self::Request(error.into())
    }
}

impl IntoResponse for Failure {
    fn into_response(self) -> Response {
        match self {
            Self::File(ApiError(StatusCode::UNPROCESSABLE_ENTITY, message)) => (
                StatusCode::UNPROCESSABLE_ENTITY,
                Json(serde_json::json!({"error":message,"code":"invalid_file"})),
            )
                .into_response(),
            Self::Request(error) | Self::File(error) => error.into_response(),
        }
    }
}

impl Source {
    pub(super) async fn resolve(
        self,
        state: &Library,
        profile: Profile,
        file_name: &str,
    ) -> Result<StdFile, ApiError> {
        match self {
            Self::Local(file) => Ok(file),
            Self::Inbox { name, version } => {
                inbox::snapshot(
                    state,
                    profile,
                    &name,
                    file_name,
                    &version,
                    state.limits.archive_bytes,
                )
                .await
            }
        }
    }
}

/// A cross-origin HTML form can post multipart data with the session cookie,
/// but cannot set this non-simple header. Projects does not allow CORS.
pub(super) fn require_header(headers: &HeaderMap) -> Result<(), ApiError> {
    if !headers.get_all("X-Prism3D-Upload").iter().eq(["1"]) {
        return Err(ApiError(
            StatusCode::FORBIDDEN,
            "Open Projects to upload a file.",
        ));
    }
    Ok(())
}

pub(super) async fn receive(
    multipart: Multipart,
    limits: Limits,
    mode: Mode,
) -> Result<(Import, Source), Failure> {
    timeout(UPLOAD_TIMEOUT, parse(multipart, limits, mode))
        .await
        .map_err(|_| ApiError(StatusCode::REQUEST_TIMEOUT, "Upload timed out. Try again."))?
}

struct Form {
    fields: HashMap<String, String>,
    file: Option<(String, StdFile)>,
}

async fn read_form(mut multipart: Multipart, limits: Limits, mode: Mode) -> Result<Form, Failure> {
    let mut fields = HashMap::new();
    let mut file = None;
    while let Some(field) = multipart.next_field().await.map_err(multipart_failed)? {
        match field.name() {
            Some("file") if file.is_none() => {
                let name = file_name(&field, mode).map_err(Failure::File)?;
                file = Some((name, spool(field, limits.archive_bytes).await?));
            }
            Some(name) if allowed_text(&fields, name, &field, mode) => {
                let name = name.to_owned();
                fields.insert(name, read_text(field).await?);
            }
            _ => return Err(ApiError::invalid("Unexpected or repeated import field.").into()),
        }
    }
    Ok(Form { fields, file })
}

fn allowed_text(
    fields: &HashMap<String, String>,
    name: &str,
    field: &Field<'_>,
    mode: Mode,
) -> bool {
    import_field(name, mode) && field.file_name().is_none() && !fields.contains_key(name)
}

fn listing_url(url: Option<String>, mode: Mode) -> Result<Option<String>, ApiError> {
    match url {
        Some(url) if credential_free_http_url(&url).is_some() => Ok(Some(url)),
        None if mode == Mode::OwnDesign => Ok(None),
        _ => Err(ApiError::invalid(
            "Enter an http or https listing URL without credentials.",
        )),
    }
}

async fn parse(
    multipart: Multipart,
    limits: Limits,
    mode: Mode,
) -> Result<(Import, Source), Failure> {
    let Form { mut fields, file } = read_form(multipart, limits, mode).await?;
    let (file_name, source) = match mode {
        Mode::Listing => import_source(file, &mut fields)?,
        Mode::OwnDesign => local_source(file, &fields)?,
        Mode::Attributed => return Err(ApiError::invalid("Use a reviewed import plan.").into()),
    };
    let import_id = fields
        .remove("import_id")
        .and_then(|id| Uuid::parse_str(&id).ok())
        .ok_or_else(|| ApiError::invalid("An import ID (UUID) is required."))?;
    let source_url = listing_url(fields.remove("source_url"), mode)?;
    Ok((
        Import {
            mode,
            method: match &source {
                Source::Local(_) => "device",
                Source::Inbox { .. } => "inbox",
            },
            import_id,
            location_id: fields
                .remove("location_id")
                .map(|id| {
                    Uuid::parse_str(&id)
                        .map_err(|_| ApiError::invalid("Choose a valid storage location."))
                })
                .transpose()?,
            title: fields.remove("title").and_then(|title| non_empty(&title)),
            source_url,
            creator: fields
                .remove("creator")
                .filter(|text| !text.trim().is_empty()),
            license: fields
                .remove("license")
                .filter(|text| !text.trim().is_empty()),
            file_name,
            discovery: discovery(&mut fields),
        },
        source,
    ))
}

fn local_source(
    file: Option<(String, StdFile)>,
    fields: &HashMap<String, String>,
) -> Result<(String, Source), ApiError> {
    if fields.get("storage_basis").map(String::as_str) != Some("own_design") {
        return Err(ApiError::invalid(
            "Confirm this is your own design for managed storage.",
        ));
    }
    if !fields.contains_key("location_id") {
        return Err(ApiError::invalid("Choose a storage location."));
    }
    let (name, file) = file.ok_or_else(|| ApiError::invalid("Choose one local design file."))?;
    Ok((name, Source::Local(file)))
}

fn import_source(
    file: Option<(String, StdFile)>,
    fields: &mut HashMap<String, String>,
) -> Result<(String, Source), ApiError> {
    match (
        file,
        fields.remove("inbox"),
        fields.remove("inbox_file"),
        fields.remove("inbox_version"),
    ) {
        (Some((name, file)), None, None, None) => Ok((name, Source::Local(file))),
        (None, Some(name), Some(file_name), Some(version))
            if valid_file_name(&file_name) && fields.contains_key("location_id") =>
        {
            Ok((file_name, Source::Inbox { name, version }))
        }
        _ => Err(ApiError::invalid(
            "Choose one .3mf file from your device or Inbox.",
        )),
    }
}

fn import_field(name: &str, mode: Mode) -> bool {
    match name {
        "import_id" | "location_id" | "title" | "source_url" | "creator" | "license" => true,
        "storage_basis" => mode == Mode::OwnDesign,
        "inbox"
        | "inbox_file"
        | "inbox_version"
        | "search_title"
        | "search_snippet"
        | "search_thumbnail_url" => mode == Mode::Listing,
        _ => false,
    }
}

fn non_empty(text: &str) -> Option<String> {
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

fn discovery(fields: &mut HashMap<String, String>) -> Option<Discovery> {
    let title = fields
        .remove("search_title")
        .and_then(|text| non_empty(&text));
    let snippet = fields
        .remove("search_snippet")
        .and_then(|text| non_empty(&text));
    let thumbnail_url = fields
        .remove("search_thumbnail_url")
        .and_then(|url| crate::discover::brave_preview_url(&url));
    if title.is_none() && snippet.is_none() && thumbnail_url.is_none() {
        return None;
    }
    Some(Discovery {
        title,
        snippet,
        thumbnail_url,
    })
}

fn file_name(field: &Field<'_>, mode: Mode) -> Result<String, ApiError> {
    let name = field.file_name().unwrap_or_default();
    if mode == Mode::OwnDesign {
        return design_name(name);
    }
    if !valid_file_name(name) {
        return Err(ApiError::invalid("Choose one .3mf file with a valid name."));
    }
    Ok(name.to_owned())
}

pub(super) fn design_name(name: &str) -> Result<String, ApiError> {
    let name = files::file_name(name)?;
    if !matches!(files::kind(&name), "source" | "exchange" | "mesh" | "print") {
        return Err(ApiError::invalid(
            "Choose a CAD, exchange, mesh or 3MF design file.",
        ));
    }
    Ok(name)
}

pub(super) fn valid_file_name(name: &str) -> bool {
    safe_name(name) && has_3mf_extension(name)
}

pub(super) fn safe_name(name: &str) -> bool {
    name.len() <= MAX_NAME
        && !name.trim().is_empty()
        && !name.contains(['/', '\\', ':'])
        && !name.chars().any(char::is_control)
}

pub(super) fn has_3mf_extension(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(stem, extension)| {
        !stem.trim().is_empty() && extension.eq_ignore_ascii_case("3mf")
    })
}

pub(super) async fn spool(mut field: Field<'_>, mut remaining: u64) -> Result<StdFile, ApiError> {
    let file = tokio::task::spawn_blocking(tempfile::tempfile)
        .await
        .map_err(|_| ApiError::local("create upload temp file"))?
        .map_err(|_| ApiError::local("create upload temp file"))?;
    let mut file = File::from_std(file);
    while let Some(chunk) = field.chunk().await.map_err(multipart_failed)? {
        remaining = remaining
            .checked_sub(chunk.len() as u64)
            .ok_or_else(ApiError::size_limit)?;
        file.write_all(&chunk)
            .await
            .map_err(|_| ApiError::local("spool upload"))?;
    }
    file.flush()
        .await
        .map_err(|_| ApiError::local("flush upload"))?;
    Ok(file.into_std().await)
}

pub(super) async fn read_text(mut field: Field<'_>) -> Result<String, ApiError> {
    let mut bytes = Vec::new();
    while let Some(chunk) = field.chunk().await.map_err(multipart_failed)? {
        if chunk.len() > MAX_IMPORT_TEXT_BYTES - bytes.len() {
            return Err(ApiError::invalid(
                "Import text fields must be at most 4096 bytes.",
            ));
        }
        bytes.extend_from_slice(&chunk);
    }
    String::from_utf8(bytes)
        .ok()
        .filter(|text| !text.contains('\0'))
        .ok_or_else(|| ApiError::invalid("Import text fields must be valid UTF-8 text."))
}

pub(super) fn stage_error(error: three_mf::Error) -> ApiError {
    use std::io::ErrorKind;
    use three_mf::Error;
    match error {
        Error::Limit(_) => ApiError::size_limit(),
        Error::Io(error)
            if !matches!(
                error.kind(),
                ErrorKind::InvalidData | ErrorKind::UnexpectedEof
            ) =>
        {
            ApiError::local("stage package")
        }
        _ => ApiError::invalid("The file is not a supported 3MF package."),
    }
}

pub(super) fn multipart_failed(error: MultipartError) -> ApiError {
    match error.status() {
        StatusCode::PAYLOAD_TOO_LARGE => ApiError::size_limit(),
        _ => ApiError(
            StatusCode::BAD_REQUEST,
            "Could not read the multipart upload.",
        ),
    }
}
