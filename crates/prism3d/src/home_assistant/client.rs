//! Use the Home Assistant WebSocket API. Keep credentials and protocol errors off the wire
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

#[derive(Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(super) enum SwitchState {
    On,
    Off,
}

/// A switch whose registry owner and readable on/off state were verified on this connection.
pub(super) struct VerifiedSwitch {
    socket: Socket,
    device_id: String,
    entity_id: String,
}

pub(super) struct SwitchCommand(Socket);

const SWITCH_COMMAND_ID: u32 = 4;

impl VerifiedSwitch {
    pub async fn find(
        connection: &Connection,
        device_id: &str,
        entity_id: String,
    ) -> Result<Option<Self>, Error> {
        if !entity_id.strip_prefix("switch.").is_some_and(|name| {
            !name.is_empty()
                && name
                    .bytes()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
        }) {
            return Ok(None);
        }
        timeout(DEADLINE, async {
            let mut socket = authenticate(connection).await?;
            let entities = entity_registry(&mut socket, 1).await?;
            let states = state_snapshot(&mut socket, 2).await?;
            let readings = entities.into_device_readings(states);
            Ok(readings
                .has_known_plug_state(device_id, &entity_id)
                .then(|| Self {
                    socket,
                    device_id: device_id.to_owned(),
                    entity_id,
                }))
        })
        .await
        .map_err(|_| Error::Unreachable)?
    }

    pub fn entity_id(&self) -> &str {
        &self.entity_id
    }

    /// Last provider read before dispatch, on the same authenticated socket. HA does not
    /// condition `call_service` on registry ownership; this narrows the race, not removes it.
    pub async fn verify_owner(&mut self) -> Result<bool, Error> {
        let registry = entity_registry(&mut self.socket, 3).await?;
        Ok(registry.owns_entity(&self.device_id, &self.entity_id))
    }

    pub async fn dispatch(mut self, state: SwitchState) -> Result<SwitchCommand, Error> {
        let service = match state {
            SwitchState::On => "turn_on",
            SwitchState::Off => "turn_off",
        };
        let request = json!({
            "id": SWITCH_COMMAND_ID, "type": "call_service", "domain": "switch", "service": service,
            "target": {"entity_id": self.entity_id}
        });
        send(&mut self.socket, request).await?;
        Ok(SwitchCommand(self.socket))
    }
}

impl SwitchCommand {
    pub async fn confirm(mut self) -> Result<(), Error> {
        timeout(
            DEADLINE,
            successful_reply::<Value>(&mut self.0, SWITCH_COMMAND_ID),
        )
        .await
        .map_err(|_| Error::Unreachable)?
        .map(drop)
    }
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
    successful_reply(socket, id)
        .await?
        .ok_or(Error::UnexpectedReply)
}

async fn successful_reply<T: for<'de> Deserialize<'de>>(
    socket: &mut Socket,
    id: u32,
) -> Result<Option<T>, Error> {
    let reply: Reply<T> = receive(socket).await?;
    if reply.kind != "result" || reply.id != id || !reply.success {
        return Err(Error::UnexpectedReply);
    }
    Ok(reply.result)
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
