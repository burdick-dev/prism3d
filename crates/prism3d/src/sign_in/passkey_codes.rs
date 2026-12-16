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
use webauthn_rs::prelude::RegisterPublicKeyCredential;

use super::cookie::Way;
use super::device_codes;
use super::passkey_store;
use super::passkeys::Ceremony;
use super::passkeys::begun;
use super::passkeys::ceremony;
use super::passkeys::discoverable;
use super::passkeys::failed;
use super::passkeys::refused;
use super::passkeys::relying_party;
use super::passkeys::signed_in;
use super::profiles;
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

#[derive(Deserialize)]
pub(super) struct AddBody {
    credential: RegisterPublicKeyCredential,
    label: Option<String>,
}

/// Adds the passkey the browser just made to the code's profile, using up the code, and signs in
/// with it.
pub(super) async fn add(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<AddBody>,
) -> Response {
    let Some(party) = relying_party(&state.public_url) else {
        return refused(StatusCode::NOT_FOUND, "unavailable");
    };
    let Some(Ceremony::AddPasskey {
        code,
        profile,
        registration,
    }) = ceremony(&state, &headers).await
    else {
        return refused(StatusCode::FORBIDDEN, "denied");
    };
    let Ok(passkey) = party.finish_passkey_registration(&body.credential, &registration) else {
        return refused(StatusCode::FORBIDDEN, "denied");
    };
    let label = body
        .label
        .as_deref()
        .and_then(profiles::profile_name)
        .unwrap_or_else(|| "Passkey".to_string());
    match add_with_code(&state, code, profile, &passkey, &label).await {
        Ok(Some(id)) => signed_in(&state, Way::Passkey(id), profile),
        Ok(None) => refused(StatusCode::CONFLICT, "code"),
        Err(error) => failed("passkey add", &error),
    }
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
