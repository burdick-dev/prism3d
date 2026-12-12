//! Read the Home Assistant WebSocket API. Keep credentials and protocol errors off the wire
//! back to the browser.

use std::time::Duration;

use futures::{SinkExt, StreamExt};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::net::TcpStream;
use tokio::time::timeout;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async};
use url::Url;

use super::devices::{Device, DeviceReadings, Entities, Registry, State};
use super::store::Connection;

const DEADLINE: Duration = Duration::from_secs(10);
type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

#[derive(Debug)]
pub(super) enum Error {
    Rejected,
    Unreachable,
    UnexpectedReply,
}

pub(super) fn workshop_url(input: &str) -> Option<String> {
    let url = Url::parse(input.trim()).ok()?;
    if !matches!(url.scheme(), "http" | "https")
        || !url.has_host()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return None;
    }
    Some(url.as_str().trim_end_matches('/').to_owned())
}

pub(super) async fn check(connection: &Connection) -> Result<(), Error> {
    timeout(DEADLINE, authenticate(connection))
        .await
        .map_err(|_| Error::Unreachable)?
        .map(drop)
}

pub(super) async fn discover(connection: &Connection) -> Result<Vec<Device>, Error> {
    timeout(DEADLINE, async {
        let mut socket = authenticate(connection).await?;
        let registry = Registry {
            devices: command(&mut socket, 1, "config/device_registry/list").await?,
            areas: command(&mut socket, 2, "config/area_registry/list").await?,
            entities: entity_registry(&mut socket, 3).await?,
            states: state_snapshot(&mut socket, 4).await?,
        };
        Ok(registry.into_devices())
    })
    .await
    .map_err(|_| Error::Unreachable)?
}

pub(super) async fn states(connection: &Connection) -> Result<Vec<State>, Error> {
    timeout(DEADLINE, async {
        let mut socket = authenticate(connection).await?;
        state_snapshot(&mut socket, 1).await
    })
    .await
    .map_err(|_| Error::Unreachable)?
}

pub(super) async fn device_readings(connection: &Connection) -> Result<DeviceReadings, Error> {
    timeout(DEADLINE, async {
        let mut socket = authenticate(connection).await?;
        let entities = entity_registry(&mut socket, 1).await?;
        let states = state_snapshot(&mut socket, 2).await?;
        Ok(entities.into_device_readings(states))
    })
    .await
    .map_err(|_| Error::Unreachable)?
}

async fn entity_registry(socket: &mut Socket, id: u32) -> Result<Entities, Error> {
    command(socket, id, "config/entity_registry/list_for_display").await
}

async fn state_snapshot(socket: &mut Socket, id: u32) -> Result<Vec<State>, Error> {
    command(socket, id, "get_states").await
}

async fn authenticate(connection: &Connection) -> Result<Socket, Error> {
    let mut url =
        Url::parse(&format!("{}/api/websocket", connection.url)).map_err(|_| Error::Unreachable)?;
    let scheme = if url.scheme() == "https" { "wss" } else { "ws" };
    url.set_scheme(scheme).map_err(|_| Error::Unreachable)?;
    let (mut socket, _) = connect_async(url.as_str())
        .await
        .map_err(|_| Error::Unreachable)?;
    let ready: Auth = receive(&mut socket).await?;
    if ready.kind != "auth_required" {
        return Err(Error::UnexpectedReply);
    }
    send(
        &mut socket,
        json!({"type": "auth", "access_token": connection.access_token}),
    )
    .await?;
    let reply: Auth = receive(&mut socket).await?;
    match reply.kind.as_str() {
        "auth_ok" => Ok(socket),
        "auth_invalid" => Err(Error::Rejected),
        _ => Err(Error::UnexpectedReply),
    }
}

#[derive(Deserialize)]
struct Auth {
    #[serde(rename = "type")]
    kind: String,
}

#[derive(Deserialize)]
struct Reply<T> {
    #[serde(rename = "type")]
    kind: String,
    id: u32,
    success: bool,
    result: Option<T>,
}

async fn command<T: for<'de> Deserialize<'de>>(
    socket: &mut Socket,
    id: u32,
    kind: &str,
) -> Result<T, Error> {
    send(socket, json!({"id": id, "type": kind})).await?;
    let reply: Reply<T> = receive(socket).await?;
    if reply.kind != "result" || reply.id != id || !reply.success {
        return Err(Error::UnexpectedReply);
    }
    reply.result.ok_or(Error::UnexpectedReply)
}

async fn send(socket: &mut Socket, value: Value) -> Result<(), Error> {
    socket
        .send(Message::Text(value.to_string().into()))
        .await
        .map_err(|_| Error::Unreachable)
}

async fn receive<T: for<'de> Deserialize<'de>>(socket: &mut Socket) -> Result<T, Error> {
    while let Some(message) = socket.next().await {
        match message.map_err(|_| Error::Unreachable)? {
            Message::Text(text) => {
                return serde_json::from_str(&text).map_err(|_| Error::UnexpectedReply);
            }
            Message::Ping(_) | Message::Pong(_) => continue,
            _ => return Err(Error::UnexpectedReply),
        }
    }
    Err(Error::Unreachable)
}
