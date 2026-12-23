//! A visible fleet asks for a check, never for particular provider IDs.

use axum::Json;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::IntoResponse;
use serde::Deserialize;
use uuid::Uuid;

use super::{
    Accounts, Action, ApiError, ApiResult, AppState, DetailTarget, Failure, Profile, accounts,
    current_profile, fleet::Request, run_check,
};
use crate::prusa::store::fleet::poll::Batch;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Demand {
    account_id: Uuid,
    revision: Uuid,
}

pub(super) struct Poll<'a> {
    pub(super) batch: Batch,
    state: &'a AppState,
    cookies: HeaderMap,
}

impl Poll<'_> {
    async fn authorize(&self, owner: Uuid) -> ApiResult<()> {
        if current_profile(self.state, &self.cookies).await != Some(owner) {
            return Err(ApiError::Status(StatusCode::UNAUTHORIZED));
        }
        Ok(())
    }

    pub(super) async fn active(
        &self,
        account: &Accounts<'_>,
        action: Action,
        target: Option<DetailTarget>,
    ) -> Result<bool, Failure> {
        let eligible = match target {
            Some(target) => self.batch.eligible(account, action, target).await?,
            None => true,
        };
        // A false result skips one detail; losing the session stops the whole probe.
        self.authorize(account.profile)
            .await
            .map_err(|_api_error| Failure::Unavailable)?;
        Ok(eligible)
    }
}

/// A revoked session is not a provider failure. Do not delay a subsequent
/// authorized request or publish any result from the old viewer.
pub(super) async fn confirm_viewer(
    request: Option<&Request<'_>>,
    account: &Accounts<'_>,
    action: Action,
    check: Uuid,
) -> ApiResult<()> {
    if let Some(Request::Poll(poll)) = request
        && let Err(error) = poll.authorize(account.profile).await
    {
        account.cancel_poll(action, check).await?;
        return Err(error);
    }
    Ok(())
}

pub(super) async fn poll(
    State(state): State<AppState>,
    Profile(profile): Profile,
    headers: HeaderMap,
    Json(demand): Json<Demand>,
) -> ApiResult {
    let mut cookies = HeaderMap::new();
    for value in headers.get_all(header::COOKIE) {
        cookies.append(header::COOKIE, value.clone());
    }
    drop(headers);
    let action = Action {
        id: demand.account_id,
        revision: demand.revision,
    };
    let account = accounts(&state, profile, false).await?;
    let check = Uuid::new_v4();
    let Some((saved, batch)) = account.poll_due(action, check).await? else {
        return Ok(StatusCode::NO_CONTENT.into_response());
    };
    let request = Request::Poll(Poll {
        batch,
        state: &state,
        cookies,
    });
    run_check(&account, action, check, saved, Some(request)).await
}
