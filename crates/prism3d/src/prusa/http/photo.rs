//! One private cloud image per explicit request. No telemetry update, media
//! cache, workshop fan-out, or fallback to a different account or camera.

use axum::Json;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use uuid::Uuid;

use super::fleet::Target;
use super::{AppState, Profile, accounts, provider_error};
use crate::error::{ApiError, ApiResult, internal};
use crate::prusa::Failure;
use crate::prusa::store::{self, Accounts, Check, PhotoTarget, STALE};
use printer_service::permissions::Action as Permission;

pub(super) async fn get(
    State(state): State<AppState>,
    Profile(profile): Profile,
    headers: HeaderMap,
    Json(target): Json<Target>,
) -> ApiResult {
    let account = accounts(&state, profile, false).await?;
    let check = Uuid::new_v4();
    let action = target.action();
    let (saved, binding) = account.checkout_photo(action, check, target.id).await?;
    let mut grant = account.open(&saved).ok_or(STALE)?;
    let active = || active(&state, &headers, &account, check, &target, &binding);
    let result = match super::verified(&account, &saved, check, &mut grant).await? {
        Ok(session) => {
            session
                .photo(&binding.key, binding.hardware.as_deref(), active)
                .await
        }
        Err(error) => Err(error),
    };

    // A missing camera or corrupt JPEG must not put printer status checks
    // into backoff. A provider throttle, however, affects the whole account.
    let outcome = match &result {
        Err(error @ Failure::Limited(_)) => Check::Failed(error),
        _ => Check::Photo,
    };
    let tokens = (!matches!(result, Err(Failure::Reconnect))).then_some(&grant.tokens);
    let grant_hold = state
        .recheck(
            &headers,
            Permission::Personal {
                owner: profile.into(),
            },
        )
        .await
        .map_err(internal("recheck Prusa photo viewer"))?;
    let mut tx = account.checked(&saved, check, tokens, outcome).await?;
    let current = account
        .photo_target((&mut tx).into(), action, target.id)
        .await;
    // Release the lease and preserve any token change even when the
    // session or the selected binding disappeared during provider I/O.
    store::commit(tx).await?;
    if grant_hold.is_none() {
        return Err(ApiError::Status(StatusCode::UNAUTHORIZED));
    }
    if current? != binding {
        return Err(STALE);
    }
    let photo = result.map_err(provider_error)?;
    Ok((
        [
            ("content-type", "image/jpeg".to_owned()),
            ("x-content-type-options", "nosniff".to_owned()),
            ("x-prusa-captured-at", photo.captured_at),
            ("x-prusa-age-seconds", photo.age_seconds.to_string()),
        ],
        photo.jpeg,
    )
        .into_response())
}

async fn active(
    state: &AppState,
    headers: &HeaderMap,
    account: &Accounts<'_>,
    check: Uuid,
    target: &Target,
    binding: &PhotoTarget,
) -> Result<(), Failure> {
    account.active(target.action().id, check).await?;
    let current = account
        .photo_target(account.pool.into(), target.action(), target.id)
        .await
        .or(Err(Failure::Unavailable))?;
    if current != *binding || state.current_profile(headers).await != Some(account.profile) {
        return Err(Failure::Unavailable);
    }
    Ok(())
}
