//! Attribution describes a save. It does not authorize operations on the project.
use sea_query::{Expr, ExprTrait, JoinType, Query};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use super::{ApiError, credential_free_http_url, presentation::Embedded};
use crate::database::{Engine, Transaction, expressions, query_tx};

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
    tx: &mut Transaction<'_>,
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
    let user = user
        .map(serde_json::to_value)
        .transpose()
        .map_err(|error| sqlx::Error::Encode(Box::new(error)))?;
    let source = Query::select()
        .column(("r", "id"))
        .expr(attribution(tx.engine(), method, user, extracted))
        .from_as("project_file_revisions", "r")
        .join_as(
            JoinType::LeftJoin,
            "project_artifacts",
            "a",
            Expr::col(("a", "id")).equals(("r", "source_artifact_id")),
        )
        .and_where(Expr::col(("r", "id")).eq(revision))
        .take();
    let query = Query::insert()
        .into_table("project_revision_credits")
        .columns(["revision_id", "attribution"])
        .select_from(source)
        .expect("the credited revision and payload fill both columns")
        .take();
    query_tx!(tx, query, query_with, execute)?;
    Ok(())
}

fn attribution(engine: Engine, method: &str, user: Option<Value>, embedded: Option<Value>) -> Expr {
    if engine == Engine::Sqlite {
        return sqlite_attribution(method, user, embedded);
    }
    // Strip nulls from attribution before attaching the slice's metadata.
    Expr::cust_with_exprs(
        "jsonb_strip_nulls(jsonb_build_object(
            'method',$1::text,'acquired_at',coalesce(a.created_at,r.saved_at),
            'user',coalesce($2::jsonb,jsonb_build_object(
                'creator',r.creator,'source_url',r.source_url,'license',r.license)),
            'embedded',coalesce($3::jsonb,'{}'::jsonb)))
         || case when a.id is null then '{}'::jsonb else jsonb_build_object(
            'slice',jsonb_build_object('kind',a.kind,'plates',a.plates)) end",
        [Expr::val(method), Expr::val(user), Expr::val(embedded)],
    )
}

fn sqlite_attribution(method: &str, user: Option<Value>, embedded: Option<Value>) -> Expr {
    // Claims and extracted metadata are flat string-valued objects; strip
    // their nulls before binding. The SQL fallback uses the saved claims.
    let strip = |mut value: Value| {
        if let Some(object) = value.as_object_mut() {
            object.retain(|_, value| !Value::is_null(value));
        }
        value
    };
    Expr::cust_with_exprs(
        "json_patch(json_object(
            'method', ?, 'acquired_at', ?,
            'user', json(coalesce(?, (
                select json_group_object(key, value)
                from json_each(json_object('creator', r.creator, 'source_url', r.source_url, 'license', r.license))
                where type <> 'null'))),
            'embedded', json(coalesce(?, '{}'))),
         case when a.id is null then '{}' else json_object(
            'slice', json_object('kind', a.kind, 'plates', json(a.plates))) end)",
        [
            Expr::val(method),
            expressions::json_timestamp(Engine::Sqlite, Expr::cust("coalesce(a.created_at,r.saved_at)")),
            Expr::val(user.map(strip)),
            Expr::val(embedded.map(strip)),
        ],
    )
}
