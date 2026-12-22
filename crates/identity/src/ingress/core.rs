//! Fixed Supervisor endpoints. Never derive a destination from request headers.
//! No redirect, ambient HTTP proxy, raw response logging or cached grants.

use std::sync::Arc;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use http::StatusCode;
use serde::Deserialize;
use serde_json::json;
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::{Message, protocol::WebSocketConfig};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async_with_config};

use super::{ADMIN, DENIED, Role, UNAVAILABLE};

const LIMIT: usize = 1 << 20;
const TIMEOUT: Duration = Duration::from_secs(5);
type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

#[derive(Clone)]
pub(super) struct Core {
    http: reqwest::Client,
    token: Arc<str>,
    #[cfg(any(test, feature = "ingress-fixture"))]
    endpoint: Option<std::net::SocketAddr>,
}

impl Core {
    pub(super) fn new(token: String) -> Result<Self, &'static str> {
        if token.is_empty() || !token.bytes().all(|c| c.is_ascii_graphic()) {
            return Err("SUPERVISOR_TOKEN is required for Home Assistant ingress");
        }
        let http = reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(TIMEOUT)
            .build()
            .map_err(|error| {
                tracing::error!(%error, "the Supervisor client could not be built");
                "Could not initialize the Supervisor client"
            })?;
        Ok(Self {
            http,
            token: token.into(),
            #[cfg(any(test, feature = "ingress-fixture"))]
            endpoint: None,
        })
    }

    #[cfg(any(test, feature = "ingress-fixture"))]
    pub(super) fn fixture(&mut self, endpoint: std::net::SocketAddr) {
        self.endpoint = Some(endpoint);
    }

    fn authority(&self) -> String {
        #[cfg(any(test, feature = "ingress-fixture"))]
        if let Some(address) = self.endpoint {
            return address.to_string();
        }
        "supervisor".into()
    }

    pub(super) async fn confirm(&self, id: &str, role: Role) -> Result<(), StatusCode> {
        tokio::time::timeout(TIMEOUT, async {
            self.check_version().await?;
            let users = self.users().await?;
            let mut matches = users.iter().filter(|user| user.id == id);
            let user = matches.next().ok_or(DENIED)?;
            if matches.next().is_some() || user.role()? != role {
                return Err(DENIED);
            }
            Ok(())
        })
        .await
        .map_err(|_elapsed| UNAVAILABLE)?
    }

    async fn check_version(&self) -> Result<(), StatusCode> {
        let mut response = self
            .http
            .get(format!("http://{}/info", self.authority()))
            .bearer_auth(self.token.as_ref())
            .send()
            .await
            .map_err(unanswered)?;
        if response.status() != StatusCode::OK {
            return Err(UNAVAILABLE);
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(unanswered)? {
            if bytes.len() + chunk.len() > LIMIT {
                return Err(UNAVAILABLE);
            }
            bytes.extend_from_slice(&chunk);
        }
        let info: Info = serde_json::from_slice(&bytes).map_err(unread)?;
        if info.result != "ok" || !supported(&info.data.supervisor) {
            return Err(UNAVAILABLE);
        }
        Ok(())
    }

    pub(super) async fn socket(&self) -> Result<Socket, StatusCode> {
        let url = format!("ws://{}/core/websocket", self.authority());
        let config = WebSocketConfig::default()
            .max_message_size(Some(LIMIT))
            .max_frame_size(Some(LIMIT));
        let (mut socket, _) = connect_async_with_config(url, Some(config), false)
            .await
            .map_err(unanswered)?;
        expect(&mut socket, "auth_required").await?;
        let auth = json!({"type":"auth","access_token":self.token.as_ref()});
        send(&mut socket, auth).await?;
        expect(&mut socket, "auth_ok").await?;
        Ok(socket)
    }

    async fn users(&self) -> Result<Vec<User>, StatusCode> {
        let mut socket = self.socket().await?;
        send(&mut socket, json!({"id":1,"type":"config/auth/list"})).await?;
        let reply: Reply = receive(&mut socket).await?;
        if reply.kind != "result" || reply.id != 1 || !reply.success {
            return Err(UNAVAILABLE);
        }
        Ok(reply.result)
    }
}

/// The Supervisor or Core did not answer. Why goes to the log; neither error holds the token.
fn unanswered(error: impl std::fmt::Display) -> StatusCode {
    tracing::debug!(%error, "the Supervisor did not answer");
    UNAVAILABLE
}

/// An answer of the wrong shape. Only the kind of fault is logged, not the answer.
fn unread(error: serde_json::Error) -> StatusCode {
    tracing::debug!(fault = ?error.classify(), "the Supervisor's answer could not be read");
    UNAVAILABLE
}

async fn send(socket: &mut Socket, value: serde_json::Value) -> Result<(), StatusCode> {
    socket
        .send(Message::text(value.to_string()))
        .await
        .map_err(unanswered)
}

async fn receive<T: serde::de::DeserializeOwned>(socket: &mut Socket) -> Result<T, StatusCode> {
    let Some(Ok(Message::Text(text))) = socket.next().await else {
        return Err(UNAVAILABLE);
    };
    serde_json::from_str(&text).map_err(unread)
}

async fn expect(socket: &mut Socket, expected: &str) -> Result<(), StatusCode> {
    #[derive(Deserialize)]
    struct Greeting {
        #[serde(rename = "type")]
        kind: String,
    }
    let greeting: Greeting = receive(socket).await?;
    if greeting.kind != expected {
        return Err(UNAVAILABLE);
    }
    Ok(())
}

#[derive(Deserialize)]
struct Info {
    result: String,
    data: Versions,
}

#[derive(Deserialize)]
struct Versions {
    supervisor: String,
}

/// First stable release with the sanitized X-Remote-User-Groups contract.
pub(super) fn supported(version: &str) -> bool {
    let mut parts = version.split('.');
    let mut next = || parts.next()?.parse::<u32>().ok();
    let (Some(year), Some(month), Some(patch)) = (next(), next(), next()) else {
        return false;
    };
    parts.next().is_none() && (1..=12).contains(&month) && (year, month, patch) >= (2026, 10, 4)
}

#[derive(Deserialize)]
struct Reply {
    #[serde(rename = "type")]
    kind: String,
    id: u64,
    success: bool,
    result: Vec<User>,
}

// Ignore display names and credential metadata. Core's config/auth/list
// returns all users, but only the matching record leaves this module.
#[derive(Deserialize)]
struct User {
    id: String,
    is_active: bool,
    is_owner: bool,
    system_generated: bool,
    group_ids: Vec<String>,
}

impl User {
    fn role(&self) -> Result<Role, StatusCode> {
        if !self.is_active || self.system_generated {
            return Err(DENIED);
        }
        match self.group_ids.as_slice() {
            [] if self.is_owner => Ok(Role::Admin),
            [group] if !self.is_owner || group == ADMIN => Role::parse(group),
            _ => Err(DENIED),
        }
    }
}
