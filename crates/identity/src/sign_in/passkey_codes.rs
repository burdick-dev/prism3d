//! Adding a passkey to a profile that exists with an "Add a device" or recovery code (ADR 0004).
//! Like joining, it is two requests: the code is checked first and used up once the passkey is
//! made. These routes are open, because the device they run on has no session yet.

use axum::Json;
use axum::extract::State;
use axum::http::HeaderMap;
use axum::response::Response;
use sea_query::{Expr, ExprTrait, LockType, PostgresQueryBuilder, Query};
use sea_query_sqlx::SqlxBinder;
use serde::Deserialize;
use sqlx::{AssertSqlSafe, PgConnection};
use uuid::Uuid;
use webauthn_rs::prelude::Passkey;

use super::device_codes;
use super::passkey_store;
use super::passkeys::Ceremony;
use super::passkeys::MadeBody;
use super::passkeys::failed;
use super::passkeys::found_code;
use super::passkeys::made;
use super::passkeys::registering;
use super::passkeys::saved;
use super::relying_party::available;
use crate::app::AppState;

#[derive(Deserialize)]
pub(super) struct AddOptionsBody {
    code: String,
}

/// Someone enters a device or recovery code. The passkey their browser makes will belong to the
/// profile the code was made for.
pub(super) async fn add_options(
    State(state): State<AppState>,
    Json(body): Json<AddOptionsBody>,
) -> Result<Response, Response> {
    let state = &state;
    let party = available(state)?;
    let good = found_code(
        device_codes::good(&state.pool, &body.code).await,
        "device code",
    )?;
    let held = passkey_store::credential_ids(&state.pool, good.profile)
        .await
        .map_err(|error| failed("passkey options", &error))?;
    Ok(registering(
        state,
        &party,
        good.profile,
        &good.name,
        Some(held),
        |registration| Ceremony::AddPasskey {
            code: good.id,
            profile: good.profile,
            registration,
        },
    ))
}

/// Adds the passkey the browser just made to the code's profile, using up the code, and signs in
/// with it.
pub(super) async fn add(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<MadeBody>,
) -> Result<Response, Response> {
    let made = made(&state, &headers, body, |ceremony| match ceremony {
        Ceremony::AddPasskey { code, profile, .. } => Some((code, profile)),
        _ => None,
    })
    .await?;
    let (code, profile) = made.asked;
    let result = add_with_code(&state, code, profile, &made.passkey, &made.label).await;
    Ok(saved(&state, result, profile, "passkey add"))
}

/// Uses up the code and adds the passkey, holding the profile so it cannot be removed between the
/// two. None when the code or the profile went first.
async fn add_with_code(
    state: &AppState,
    code: Uuid,
    profile: Uuid,
    passkey: &Passkey,
    label: &str,
) -> Result<Option<(Uuid, i64)>, sqlx::Error> {
    let mut change = state.pool.begin().await?;
    let (sql, args) = Query::select()
        .column("access_version")
        .from("profiles")
        .and_where(Expr::col("id").eq(profile))
        .and_where(Expr::col("suspended").not())
        .lock(LockType::Update)
        .build_sqlx(PostgresQueryBuilder);
    let version: Option<i64> = sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_optional(&mut *change)
        .await?;
    let Some(mut version) = version else {
        return Ok(None);
    };
    let Some(kind) = device_codes::use_up(&mut change, code, profile).await? else {
        return Ok(None);
    };
    if kind == device_codes::Kind::Recovery {
        // Revoke the old sessions, lost keys and outstanding codes atomically
        // with enrollment. A failed registration rolls everything back.
        version = revoke_lost_credentials(&mut change, profile).await?;
    }
    let id = passkey_store::add(&mut change, profile, passkey, label).await?;
    change.commit().await?;
    Ok(Some((id, version)))
}

async fn revoke_lost_credentials(db: &mut PgConnection, profile: Uuid) -> sqlx::Result<i64> {
    let (sql, args) = Query::update()
        .table("profiles")
        .value("access_version", Expr::col("access_version").add(1))
        .and_where(Expr::col("id").eq(profile))
        .returning_col("access_version")
        .build_sqlx(PostgresQueryBuilder);
    let version = sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_one(&mut *db)
        .await?;
    super::profiles::revoke_codes(db, profile).await?;
    let (sql, args) = Query::delete()
        .from_table("passkeys")
        .and_where(Expr::col("profile_id").eq(profile))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(db)
        .await?;
    Ok(version)
}
