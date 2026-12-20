//! Register on first consent, never on startup, status reads or callbacks.

use std::{net::SocketAddr, sync::Arc};

use sqlx::PgPool;
use tokio::sync::OnceCell;

use super::{ISSUER, Registration, credential, http::provider_error};
use crate::error::{ApiError, ApiResult, internal};

#[derive(Clone)]
pub struct Connector {
    issuer: String,
    app: Arc<OnceCell<Registration>>,
}

impl Connector {
    pub fn enabled() -> Self {
        Self {
            issuer: ISSUER.into(),
            app: Arc::default(),
        }
    }

    /// In-process protocol fixtures. There is no runtime endpoint override.
    pub fn loopback(address: SocketAddr) -> Self {
        assert!(address.ip().is_loopback());
        Self {
            issuer: format!("http://{address}/"),
            app: Arc::default(),
        }
    }

    pub(super) async fn registration(
        &self,
        pool: &PgPool,
        origin: &str,
        allow_registration: bool,
    ) -> ApiResult<&Registration> {
        let redirect_uri = Registration::callback(origin).map_err(provider_error)?;
        let app = self
            .app
            .get_or_try_init(|| async {
                let id: Option<String> = sqlx::query_scalar(
                    "select client_id from prusa_clients where redirect_uri = $1",
                )
                .bind(&redirect_uri)
                .fetch_optional(pool)
                .await
                .map_err(internal("read Prusa client"))?;
                if let Some(client_id) = id {
                    return Ok(Registration {
                        http: Registration::client().map_err(provider_error)?,
                        client_id,
                        redirect_uri: redirect_uri.clone(),
                        issuer: self.issuer.clone(),
                    });
                }
                if !allow_registration {
                    return Err(ApiError::Unavailable("Start a new Prusa connection."));
                }
                let mut app = Registration::register_at(origin, &self.issuer)
                    .await
                    .map_err(provider_error)?;
                // Concurrent service starts must agree on the winning public client.
                app.client_id = sqlx::query_scalar(
                    "insert into prusa_clients (redirect_uri, client_id) values ($1, $2)
                         on conflict (redirect_uri) do update set client_id = prusa_clients.client_id
                         returning client_id",
                )
                .bind(&redirect_uri)
                .bind(&app.client_id)
                .fetch_one(pool)
                .await
                .map_err(internal("save Prusa client"))?;
                Ok(app)
            })
            .await?;
        if app.redirect_uri != redirect_uri || !credential(&app.client_id) {
            return Err(ApiError::Unavailable("Invalid Prusa client registration."));
        }
        Ok(app)
    }
}
