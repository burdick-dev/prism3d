use std::sync::Arc;

use axum::extract::FromRequestParts;
use axum::http::{HeaderMap, StatusCode, request::Parts};
use prism3d_host_db::{Pool, Transaction};
use prism3d_identity::{Host, ingress::VerifiedUser};
use uuid::Uuid;

use crate::error::{ApiError, ApiResult, internal};
use crate::permissions::{self, Action};
use crate::sign_in::current_profile;
use crate::{Reach, SettingsKey};

#[derive(Clone)]
pub(crate) struct AppState {
    pub pool: Pool,
    pub identity: Identity,
    pub settings_key: Option<Arc<SettingsKey>>,
    pub ai_reach: Reach,
}

#[derive(Clone)]
pub(crate) enum Identity {
    Local(Arc<Host>),
    Ingress,
}

/// Check before reading a body. Keep the same caller for later checks,
/// including when an upload, lock or provider request takes time.
pub(crate) enum SignedIn {
    Local {
        host: Arc<Host>,
        headers: HeaderMap,
        profile: Uuid,
    },
    Ingress(VerifiedUser),
}

const UNAUTHORIZED: ApiError = ApiError::Status(StatusCode::UNAUTHORIZED);

impl FromRequestParts<AppState> for SignedIn {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> ApiResult<Self> {
        match &state.identity {
            Identity::Local(host) => Ok(Self::Local {
                profile: current_profile(host, &parts.headers)
                    .await
                    .filter(|id| prism3d_identity::matches_profile(&parts.headers, *id))
                    .ok_or(UNAUTHORIZED)?,
                host: host.clone(),
                headers: parts.headers.clone(),
            }),
            Identity::Ingress => parts
                .extensions
                .get::<VerifiedUser>()
                .cloned()
                .map(Self::Ingress)
                .ok_or(UNAUTHORIZED),
        }
    }
}

impl SignedIn {
    pub fn profile(&self) -> Uuid {
        match self {
            Self::Local { profile, .. } => *profile,
            Self::Ingress(user) => user.profile(),
        }
    }

    pub async fn recheck(&self) -> ApiResult<()> {
        match self {
            Self::Local {
                host,
                headers,
                profile,
            } => {
                if current_profile(host, headers).await != Some(*profile) {
                    return Err(UNAUTHORIZED);
                }
                Ok(())
            }
            Self::Ingress(user) => self.recheck_ingress(Action::Personal(user.profile())).await,
        }
    }

    /// Local writes lock the grant in the write transaction. Core grants
    /// cannot be locked here, so check them again after external waits.
    pub async fn begin(&self, pool: &Pool, action: Action) -> ApiResult<Transaction<'static>> {
        match self {
            Self::Local { host, headers, .. } => permissions::begin(host, headers, action).await,
            Self::Ingress(_) => {
                let tx = pool.begin().await.map_err(internal("begin AI change"))?;
                self.recheck_ingress(action).await?;
                Ok(tx)
            }
        }
    }

    pub async fn recheck_ingress(&self, action: Action) -> ApiResult<()> {
        if let Self::Ingress(user) = self {
            // Ordinary role denials keep the page open. Losing the identity
            // or its current grant must also clear any remaining drafts.
            if !user.access().allows(action) {
                return Err(ApiError::Status(StatusCode::FORBIDDEN));
            }
            user.authorize(action).await.map_err(ApiError::Ingress)?;
        }
        Ok(())
    }

    /// After the choice advisory lock, hold the local profile and credential
    /// before locking providers. Ingress authority is checked at commit.
    pub async fn hold_local_choices(&self, change: &mut Transaction<'_>) -> ApiResult<()> {
        let action = Action::Personal(self.profile());
        if let Self::Local { host, headers, .. } = self
            && !permissions::recheck(host, headers, change, action)
                .await
                .map_err(internal("authorize model choices"))?
        {
            return Err(UNAUTHORIZED);
        }
        Ok(())
    }

    /// Database writes can wait on row locks. A failed final Core check
    /// drops the transaction, including edits to dependent choices.
    pub async fn commit(&self, change: Transaction<'_>, action: Action) -> ApiResult<()> {
        self.recheck_ingress(action).await?;
        change.commit().await.map_err(internal("commit AI change"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn forwarded_headers_cannot_replace_an_ingress_user() {
        // Admission must reject the request before acquiring a connection.
        let nowhere = sqlx::postgres::PgConnectOptions::new()
            .host("127.0.0.1")
            .port(1);
        let state = AppState {
            pool: Pool::Postgres(sqlx::PgPool::connect_lazy_with(nowhere)),
            identity: Identity::Ingress,
            settings_key: None,
            ai_reach: Reach::default(),
        };
        let (mut parts, ()) = axum::http::Request::new(()).into_parts();
        parts.headers = prism3d_identity::ForwardedIdentity::Admin(Uuid::new_v4()).headers();
        assert!(matches!(
            SignedIn::from_request_parts(&mut parts, &state).await,
            Err(ApiError::Status(StatusCode::UNAUTHORIZED))
        ));
        assert_eq!(
            state
                .pool
                .postgres()
                .expect("test selected Postgres")
                .size(),
            0
        );
    }
}
