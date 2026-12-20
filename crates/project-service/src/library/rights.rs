//! Public credit and private, action-specific declarations have separate
//! lifetimes. Neither a license string nor a membership is a grant.
mod access;
mod review;

pub(super) use review::routes;

use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use sqlx::{PgTransaction, types::Json};
use uuid::Uuid;

use super::{ApiError, credential_free_http_url, presentation::Embedded};
pub(super) use access::{Access, check_remix, copy_access, remixable_parents, snapshot};

pub(super) const REVIEW_BYTES: usize = 64 * 1024;

// Project-scoped, transaction-local reservations are separate from writer
// locks. Concurrent copies may proceed, but a first review cannot change
// their authorization halfway through I/O (namespace 16, publisher uses 9).
pub(super) async fn reserve_copy(
    tx: &mut PgTransaction<'_>,
    project: Uuid,
) -> Result<(), ApiError> {
    sqlx::query("select pg_advisory_xact_lock_shared(hashtextextended($1::uuid::text, 16))")
        .bind(project)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

#[derive(Default, Deserialize, Serialize)]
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
            validate_text(label)?;
        }
        for address in [&self.source_url, &self.license_url].into_iter().flatten() {
            validate_address(address)?;
        }
        Ok(())
    }
}

pub(super) fn validate_address(address: &str) -> Result<(), ApiError> {
    if address.len() > crate::MAX_IMPORT_TEXT_BYTES || credential_free_http_url(address).is_none() {
        return Err(ApiError::invalid("Use a web address without credentials."));
    }
    Ok(())
}

fn validate_text(value: &str) -> Result<(), ApiError> {
    if value.trim().is_empty() || value.len() > 4096 || value.contains('\0') {
        return Err(ApiError::invalid(
            "Provide nonempty credit or evidence of at most 4096 bytes.",
        ));
    }
    Ok(())
}

#[derive(Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Basis {
    OwnDesign,
    Permission,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Evidence {
    granted_by: String,
    reference: String,
}

#[derive(Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Decision {
    Allowed,
    Restricted,
}

// A struct (not a map) rejects duplicate action keys. Omitted means unknown.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Uses {
    managed_storage: Option<Decision>,
    editable_copy: Option<Decision>,
    zip_export: Option<Decision>,
    restore: Option<Decision>,
    remix: Option<Decision>,
}

impl Uses {
    fn allows_storage(&self) -> bool {
        self.managed_storage == Some(Decision::Allowed)
            && self.editable_copy == Some(Decision::Allowed)
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Permission {
    basis: Basis,
    evidence: Option<Evidence>,
    uses: Uses,
}

pub(super) fn unresolved() -> ApiError {
    ApiError(
        StatusCode::FORBIDDEN,
        "Review permission for managed storage and the editable copy of every file.",
    )
}

impl Permission {
    pub fn own(&self) -> bool {
        self.basis == Basis::OwnDesign
    }

    pub fn validate(&self) -> Result<(), ApiError> {
        if !self.uses.allows_storage() {
            return Err(unresolved());
        }
        match &self.evidence {
            Some(evidence) => {
                validate_text(&evidence.granted_by)?;
                validate_text(&evidence.reference)
            }
            None if self.own() => Ok(()),
            None => Err(unresolved()),
        }
    }

    pub(super) async fn save(
        &self,
        tx: &mut PgTransaction<'_>,
        revision: Uuid,
    ) -> Result<Uuid, ApiError> {
        self.validate()?;
        Ok(sqlx::query_scalar(
            "insert into project_usage_reviews (profile_id,location_id,basis,uses,evidence)
             select coalesce(r.saved_by,r.reviewed_by,r.captured_by),p.location_id,$2,jsonb_strip_nulls($3),$4
             from project_file_revisions r join project_files f on f.id=r.file_id
             join projects p on p.id=f.project_id where r.id=$1 returning id",
        )
        .bind(revision)
        .bind(if self.own() {
            "own_design"
        } else {
            "permission"
        })
        .bind(Json(&self.uses))
        .bind(self.evidence.as_ref().map(Json))
        .fetch_one(&mut **tx)
        .await?)
    }
}

impl Permission {
    // A new declaration can be narrower, but cannot shed a restriction
    // or turn a missing source grant into permission by starting over.
    pub(super) fn limit_to(&mut self, source: &Access) {
        fn intersect(requested: &mut Option<Decision>, inherited: &str) {
            match inherited {
                "allowed" => {}
                "restricted" => *requested = Some(Decision::Restricted),
                _ if *requested == Some(Decision::Restricted) => {}
                _ => *requested = None,
            }
        }
        intersect(&mut self.uses.zip_export, &source.zip_export);
        intersect(&mut self.uses.restore, &source.restore);
    }
}

pub(super) async fn record(
    tx: &mut PgTransaction<'_>,
    revision: Uuid,
    method: &str,
    user: Option<&Claims>,
    embedded: Option<&Embedded>,
    permission: Option<&Permission>,
) -> Result<(), ApiError> {
    let review = match permission {
        Some(grant) => Some(grant.save(tx, revision).await?),
        None => None,
    };
    let extracted = embedded.map(|info| {
        serde_json::json!({
            "creator": info.creator,
            "profile_author": info.profile_author,
            "profile_title": info.profile_title,
            "license": info.license
        })
    });
    sqlx::query(
        "insert into project_revision_credits (revision_id,attribution,review_id)
         select r.id,jsonb_strip_nulls(jsonb_build_object(
            'method',$2::text,'acquired_at',r.saved_at,
            'user',coalesce($3::jsonb,jsonb_build_object(
                'creator',r.creator,'source_url',r.source_url,'license',r.license)),
            'embedded',coalesce($4::jsonb,'{}'::jsonb))),$5
         from project_file_revisions r where r.id=$1",
    )
    .bind(revision)
    .bind(method)
    .bind(user.map(Json))
    .bind(extracted)
    .bind(review)
    .execute(&mut **tx)
    .await?;
    Ok(())
}
