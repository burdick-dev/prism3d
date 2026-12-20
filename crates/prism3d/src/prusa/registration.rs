//! Register on first consent, never on startup, status reads or callbacks.

use std::{net::SocketAddr, sync::Arc, time::Duration};

use reqwest::{Certificate, Client, RequestBuilder};
use sqlx::PgPool;
use tokio::sync::OnceCell;

use super::{Failure, ISSUER, RESOURCE, Registration, credential, http::provider_error};
use crate::error::{ApiError, ApiResult, internal};

/// Only the loopback test server varies. No registration, account or
/// provider response can supply a URL for a credential-bearing request.
#[derive(Clone)]
pub(super) struct Transport {
    client: Client,
    fixture: Option<SocketAddr>,
}

impl Transport {
    pub fn issuer(&self) -> String {
        match self.fixture {
            None => ISSUER.to_owned(),
            Some(address) => format!("https://{address}/"),
        }
    }

    pub fn register(&self) -> RequestBuilder {
        match self.fixture {
            None => self.client.post("https://mcp.prusa3d.com/register"),
            Some(address) => self.client.post(format!("https://{address}/register")),
        }
    }

    pub fn token(&self) -> RequestBuilder {
        match self.fixture {
            None => self.client.post("https://mcp.prusa3d.com/token"),
            Some(address) => self.client.post(format!("https://{address}/token")),
        }
    }

    pub fn mcp(&self) -> RequestBuilder {
        match self.fixture {
            None => self.client.post(RESOURCE),
            Some(address) => self.client.post(format!("https://{address}/mcp")),
        }
    }
}

#[derive(Clone)]
pub struct Connector {
    fixture: Option<(SocketAddr, Certificate)>,
    app: Arc<OnceCell<Registration>>,
}

impl Connector {
    pub fn enabled() -> Self {
        Self {
            fixture: None,
            app: Arc::default(),
        }
    }

    /// In-process protocol fixtures. There is no runtime endpoint override.
    pub fn loopback(address: SocketAddr, certificate: Certificate) -> Self {
        assert!(address.ip().is_loopback());
        Self {
            fixture: Some((address, certificate)),
            app: Arc::default(),
        }
    }

    pub(super) fn transport(&self) -> Result<Transport, Failure> {
        let mut client = Client::builder()
            .https_only(true)
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .timeout(Duration::from_secs(8));
        if let Some((_, certificate)) = &self.fixture {
            client = client
                .tls_built_in_root_certs(false)
                .add_root_certificate(certificate.clone());
        }
        Ok(Transport {
            client: client.build().map_err(|_| Failure::Unavailable)?,
            fixture: self.fixture.as_ref().map(|(address, _)| *address),
        })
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
                        transport: self.transport().map_err(provider_error)?,
                        client_id,
                        redirect_uri: redirect_uri.clone(),
                    });
                }
                if !allow_registration {
                    return Err(ApiError::Unavailable("Start a new Prusa connection."));
                }
                let mut app = Registration::register_at(origin, self)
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

#[cfg(test)]
mod tests {
    use super::Connector;
    use crate::prusa::tests::tls;

    #[tokio::test]
    async fn both_transports_reject_plain_http_before_connecting() {
        let (address, certificate) = tls::serve(axum::Router::new()).await;
        let local = Connector::loopback(address, certificate);
        for connector in [Connector::enabled(), local] {
            let transport = connector.transport().unwrap();
            let error = transport
                .client
                .get(format!("http://{address}/"))
                .send()
                .await
                .unwrap_err();
            assert!(error.is_builder());
        }
    }
}
