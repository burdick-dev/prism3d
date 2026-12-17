use std::collections::HashMap;
use std::fs::File as StdFile;
use std::time::Duration;

use axum::extract::Multipart;
use axum::extract::multipart::{Field, MultipartError};
use axum::http::StatusCode;
use tokio::fs::File;
use tokio::io::AsyncWriteExt;
use tokio::time::timeout;
use uuid::Uuid;

use super::{ApiError, Import, credential_free_http_url};
use crate::three_mf::Limits;

const MAX_TEXT: usize = 4096;
const MAX_NAME: usize = 255;
const UPLOAD_TIMEOUT: Duration = Duration::from_secs(120);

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
            Some(name @ ("import_id" | "title" | "source_url" | "creator" | "license"))
                if field.file_name().is_none() && !fields.contains_key(name) =>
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
    let title = fields.remove("title").unwrap_or_default();
    let title = title.trim();
    if title.is_empty() {
        return Err(ApiError::invalid("A project title is required."));
    }
    let source_url = fields
        .remove("source_url")
        .filter(|url| credential_free_http_url(url).is_some())
        .ok_or_else(|| {
            ApiError::invalid("Enter an http or https listing URL without credentials.")
        })?;
    Ok((
        Import {
            import_id,
            title: title.to_owned(),
            source_url,
            creator: fields.remove("creator"),
            license: fields.remove("license"),
            file_name,
        },
        file,
    ))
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
        if chunk.len() > MAX_TEXT - bytes.len() {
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
