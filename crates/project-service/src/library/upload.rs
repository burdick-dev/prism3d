use std::collections::HashMap;
use std::fs::File as StdFile;
use std::time::Duration;

use axum::extract::Multipart;
use axum::extract::multipart::{Field, MultipartError};
use axum::http::{HeaderMap, StatusCode};
use tokio::fs::File;
use tokio::io::AsyncWriteExt;
use tokio::time::timeout;
use uuid::Uuid;

use super::presentation::Discovery;
use super::{ApiError, Import, credential_free_http_url};
use crate::MAX_IMPORT_TEXT_BYTES;
use crate::three_mf::Limits;

const MAX_NAME: usize = 255;
const UPLOAD_TIMEOUT: Duration = Duration::from_secs(120);

/// A cross-origin HTML form can post multipart data with the session cookie,
/// but cannot set this non-simple header. Projects does not allow CORS.
pub(super) fn require_header(headers: &HeaderMap) -> Result<(), ApiError> {
    if !headers.get_all("X-Prism3D-Upload").iter().eq(["1"]) {
        return Err(ApiError(
            StatusCode::FORBIDDEN,
            "Open Projects to upload a 3MF file.",
        ));
    }
    Ok(())
}

pub(super) async fn receive(
    multipart: Multipart,
    limits: Limits,
) -> Result<(Import, StdFile), ApiError> {
    timeout(UPLOAD_TIMEOUT, parse(multipart, limits))
        .await
        .map_err(|_| {
            ApiError(
                StatusCode::REQUEST_TIMEOUT,
                "3MF upload timed out. Try again.",
            )
        })?
}

async fn parse(mut multipart: Multipart, limits: Limits) -> Result<(Import, StdFile), ApiError> {
    let mut fields = HashMap::new();
    let mut file = None;
    while let Some(field) = multipart.next_field().await.map_err(multipart_failed)? {
        match field.name() {
            Some("file") if file.is_none() => {
                let name = file_name(&field)?;
                file = Some((name, spool(field, limits.archive_bytes).await?));
            }
            Some(name)
                if import_field(name)
                    && field.file_name().is_none()
                    && !fields.contains_key(name) =>
            {
                let name = name.to_owned();
                fields.insert(name, read_text(field).await?);
            }
            _ => return Err(ApiError::invalid("Unexpected or repeated import field.")),
        }
    }
    let (file_name, file) = file.ok_or_else(|| ApiError::invalid("Choose one .3mf file."))?;
    let import_id = fields
        .remove("import_id")
        .and_then(|id| Uuid::parse_str(&id).ok())
        .ok_or_else(|| ApiError::invalid("An import ID (UUID) is required."))?;
    let source_url = fields
        .remove("source_url")
        .filter(|url| credential_free_http_url(url).is_some())
        .ok_or_else(|| {
            ApiError::invalid("Enter an http or https listing URL without credentials.")
        })?;
    Ok((
        Import {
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
        file,
    ))
}

fn import_field(name: &str) -> bool {
    matches!(
        name,
        "import_id"
            | "location_id"
            | "title"
            | "source_url"
            | "creator"
            | "license"
            | "search_title"
            | "search_snippet"
            | "search_thumbnail_url"
    )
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

fn file_name(field: &Field<'_>) -> Result<String, ApiError> {
    let name = field.file_name().unwrap_or_default();
    if !simple_file_name(name) || !has_3mf_extension(name) {
        return Err(ApiError::invalid("Choose one .3mf file with a valid name."));
    }
    Ok(name.to_owned())
}

fn simple_file_name(name: &str) -> bool {
    name.len() <= MAX_NAME
        && !name.contains(['/', '\\', ':'])
        && !name.chars().any(char::is_control)
}

fn has_3mf_extension(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(stem, extension)| {
        !stem.trim().is_empty() && extension.eq_ignore_ascii_case("3mf")
    })
}

async fn spool(mut field: Field<'_>, mut remaining: u64) -> Result<StdFile, ApiError> {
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

async fn read_text(mut field: Field<'_>) -> Result<String, ApiError> {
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

fn multipart_failed(error: MultipartError) -> ApiError {
    match error.status() {
        StatusCode::PAYLOAD_TOO_LARGE => ApiError::size_limit(),
        _ => ApiError(
            StatusCode::BAD_REQUEST,
            "Could not read the multipart upload.",
        ),
    }
}
