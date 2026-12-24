//! Attribution describes a save. It does not authorize operations on the project.
use serde::{Deserialize, Serialize};
use sqlx::{PgTransaction, types::Json};
use uuid::Uuid;

use super::{ApiError, credential_free_http_url, presentation::Embedded};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Claims {
    pub creator: Option<String>,
    pub profile_author: Option<String>,
    pub license: Option<String>,
    pub license_url: Option<String>,
    pub source_url: Option<String>,
}

impl Claims {
    pub fn validate(&self) -> Result<(), ApiError> {
        for label in [&self.creator, &self.profile_author, &self.license]
            .into_iter()
            .flatten()
        {
            validate_label(label)?;
        }
        for address in [&self.source_url, &self.license_url].into_iter().flatten() {
            validate_address(address)?;
        }
        Ok(())
    }
}

fn validate_label(label: &str) -> Result<(), ApiError> {
    if label.trim().is_empty() || label.len() > crate::MAX_IMPORT_TEXT_BYTES || label.contains('\0')
    {
        return Err(ApiError::invalid(
            "Provide nonempty credit of at most 4096 bytes.",
        ));
    }
    Ok(())
}

pub(super) fn validate_address(address: &str) -> Result<(), ApiError> {
    if address.len() > crate::MAX_IMPORT_TEXT_BYTES || credential_free_http_url(address).is_none() {
        return Err(ApiError::invalid("Use a web address without credentials."));
    }
    Ok(())
}

pub(super) async fn record(
    tx: &mut PgTransaction<'_>,
    revision: Uuid,
    method: &str,
    user: Option<&Claims>,
    embedded: Option<&Embedded>,
) -> Result<(), ApiError> {
    let extracted = embedded.map(|info| {
        serde_json::json!({
            "creator": info.creator,
            "profile_author": info.profile_author,
            "profile_title": info.profile_title,
            "license": info.license
        })
    });
    const INSERT_ATTRIBUTION: &str =
        "insert into project_revision_credits (revision_id,attribution)
         select r.id,jsonb_strip_nulls(jsonb_build_object(
            'method',$2::text,'acquired_at',coalesce(a.created_at,r.saved_at),
            'user',coalesce($3::jsonb,jsonb_build_object(
                'creator',r.creator,'source_url',r.source_url,'license',r.license)),
            'embedded',coalesce($4::jsonb,'{}'::jsonb)))
            || case when a.id is null then '{}'::jsonb else jsonb_build_object(
                'slice',jsonb_build_object('kind',a.kind,'plates',a.plates)) end
         from project_file_revisions r left join project_artifacts a on a.id=r.source_artifact_id
         where r.id=$1";
    // PostgreSQL builds attribution from the saved rows and strips JSON nulls before attaching slice metadata.
    // ast-grep-ignore: owner-handwritten-query
    sqlx::query(INSERT_ATTRIBUTION)
        .bind(revision)
        .bind(method)
        .bind(user.map(Json))
        .bind(extracted)
        .execute(&mut **tx)
        .await?;
    Ok(())
}
