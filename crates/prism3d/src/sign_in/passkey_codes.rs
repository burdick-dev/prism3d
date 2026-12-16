//! Adding a passkey to a profile that exists with an "Add a device" or recovery code (ADR 0004).
//! Like joining, it is two requests: the code is checked first and used up once the passkey is
//! made. These routes are open, because the device they run on has no session yet.

use axum::Json;
use axum::extract::State;
use axum::http::HeaderMap;
use axum::http::StatusCode;
use axum::response::Response;
use serde::Deserialize;
use uuid::Uuid;
use webauthn_rs::prelude::Passkey;

use super::device_codes;
use super::passkey_store;
use super::passkeys::Ceremony;
use super::passkeys::MadeBody;
use super::passkeys::begun;
use super::passkeys::discoverable;
use super::passkeys::failed;
use super::passkeys::made;
use super::passkeys::refused;
use super::passkeys::relying_party;
use super::passkeys::saved;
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
) -> Response {
    let Some(party) = relying_party(&state.public_url) else {
        return refused(StatusCode::NOT_FOUND, "unavailable");
    };
    let good = match device_codes::good(&state.pool, &body.code).await {
        Ok(Some(good)) => good,
        Ok(None) => return refused(StatusCode::CONFLICT, "code"),
        Err(error) => return failed("device code", &error),
    };
    let held = match passkey_store::credential_ids(&state.pool, good.profile).await {
        Ok(held) => held,
        Err(error) => return failed("passkey options", &error),
    };
    let (options, registration) =
        match party.start_passkey_registration(good.profile, &good.name, &good.name, Some(held)) {
            Ok(started) => started,
            Err(error) => return failed("passkey options", &error),
        };
    let ceremony = Ceremony::AddPasskey {
        code: good.id,
        profile: good.profile,
        registration,
    };
    begun(&state, &ceremony, discoverable(options))
}

/// Adds the passkey the browser just made to the code's profile, using up the code, and signs in
/// with it.
pub(super) async fn add(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<MadeBody>,
) -> Response {
    let made = match made(&state, &headers, body).await {
        Ok(made) => made,
        Err(refusal) => return refusal,
    };
    let Ceremony::AddPasskey { code, profile, .. } = made.ceremony else {
        return refused(StatusCode::FORBIDDEN, "denied");
    };
    let result = add_with_code(&state, code, profile, &made.passkey, &made.label).await;
    saved(&state, result, profile, "passkey add")
}

/// Uses up the code and adds the passkey, holding the profile so it cannot be removed between the
/// two. None when the code or the profile went first.
async fn add_with_code(
    state: &AppState,
    code: Uuid,
    profile: Uuid,
    passkey: &Passkey,
    label: &str,
) -> Result<Option<Uuid>, sqlx::Error> {
    let mut change = state.pool.begin().await?;
    let held: Option<Uuid> = sqlx::query_scalar("select id from profiles where id = $1 for share")
        .bind(profile)
        .fetch_optional(&mut *change)
        .await?;
    if held.is_none() || !device_codes::use_up(&mut change, code, profile).await? {
        return Ok(None);
    }
    let id = passkey_store::add(&mut change, profile, passkey, label).await?;
    change.commit().await?;
    Ok(Some(id))
}
