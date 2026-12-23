use axum::extract::{RawQuery, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{Html, IntoResponse, Response};
use prism3d_contracts::host::identity_v1::{Action, Identity, IdentityError};
use prism3d_identity::{Host, sign_in::see_other};

use crate::LocalIdentity;

async fn authorize(host: &Host, headers: &HeaderMap) -> Result<(), IdentityError> {
    let identity = LocalIdentity::new(host.clone());
    let (caller, _) = identity
        .verified_session(headers)
        .await
        .map_err(|error| {
            tracing::error!(%error, "could not verify the Production page session");
            IdentityError::Unavailable
        })?
        .ok_or(IdentityError::NotAdmitted)?;
    identity.authorize(&caller, Action::ViewProduction).await?;
    Ok(())
}

pub(super) async fn page(
    State(host): State<Host>,
    RawQuery(query): RawQuery,
    headers: HeaderMap,
) -> Response {
    let Some(index) = &host.web_index else {
        return StatusCode::NOT_FOUND.into_response();
    };
    match authorize(&host, &headers).await {
        Ok(()) => Html(index.to_string()).into_response(),
        Err(IdentityError::NotAdmitted) => {
            let target = match query.filter(|query| !query.is_empty()) {
                Some(query) => format!("/production?{query}"),
                None => "/production".into(),
            };
            see_other(
                &format!("/login?next={}", urlencoding::encode(&target)),
                None,
            )
        }
        Err(IdentityError::Forbidden) => StatusCode::FORBIDDEN.into_response(),
        Err(IdentityError::Unavailable) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}
