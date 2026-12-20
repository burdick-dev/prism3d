//! Use the Home Assistant WebSocket API. Keep credentials and protocol errors off the wire
//! back to the browser.

use std::time::Duration;

use futures::{FutureExt, SinkExt, StreamExt};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::net::TcpStream;
use tokio::time::{Instant, sleep_until, timeout};
use tokio_tungstenite::tungstenite::error::ProtocolError;
use tokio_tungstenite::tungstenite::{Error as WebSocketError, Message};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async};
use url::Url;

use super::devices::{Device, DeviceReadings, Entities, Registry, State};
use super::store::Connection;

const DEADLINE: Duration = Duration::from_secs(10);
const PONG_DEADLINE: Duration = Duration::from_secs(5);
type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

#[derive(Clone, Copy, Debug)]
pub(super) enum Error {
    Rejected,
    RefusedUpgrade,
    Unreachable,
    HeartbeatTimedOut,
    UnexpectedReply,
}

impl Error {
    pub(super) fn reason(self) -> &'static str {
        match self {
            Self::Rejected => "Home Assistant rejected the access token.",
            Self::RefusedUpgrade => "Home Assistant refused the WebSocket connection.",
            Self::Unreachable => "Home Assistant could not be reached.",
            Self::HeartbeatTimedOut => "Home Assistant did not answer the heartbeat.",
            Self::UnexpectedReply => "Home Assistant could not provide the requested data.",
        }
    }

    pub(super) fn can_retry(self) -> bool {
        matches!(self, Self::Unreachable | Self::HeartbeatTimedOut)
    }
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

pub(super) async fn check(connection: &Connection) -> Result<Heartbeat, Error> {
    let socket = timeout(DEADLINE, authenticate(connection))
        .await
        .map_err(|_| Error::Unreachable)??;
    let mut heartbeat = Heartbeat { socket, id: 0 };
    heartbeat.ping().await?;
    Ok(heartbeat)
}

/// Only JSON heartbeats run on this socket; discovery, readings and controls use their own.
pub(super) struct Heartbeat {
    socket: Socket,
    id: u64,
}

impl Heartbeat {
    pub(super) async fn next(&mut self, interval: Duration) -> Result<(), Error> {
        let next = Instant::now() + interval;
        // Keep reading while idle so a peer close doesn't wait for the next ping.
        loop {
            tokio::select! {
                biased;
                _ = sleep_until(next) => break,
                reply = receive::<HeartbeatReply>(&mut self.socket) => {
                    reply?.verify_not_rejected()?;
                }
            }
        }
        self.ping().await
    }

    async fn ping(&mut self) -> Result<(), Error> {
        self.id += 1;
        timeout(PONG_DEADLINE, exchange_ping(&mut self.socket, self.id))
            .await
            .map_err(|_| Error::HeartbeatTimedOut)?
    }
}

async fn exchange_ping(socket: &mut Socket, id: u64) -> Result<(), Error> {
    send(socket, json!({"type": "ping", "id": id})).await?;
    loop {
        let reply: HeartbeatReply = receive(socket).await?;
        reply.verify_not_rejected()?;
        if reply.id == Some(id) {
            return (reply.kind == "pong")
                .then_some(())
                .ok_or(Error::UnexpectedReply);
        }
    }
}

#[derive(Deserialize)]
struct HeartbeatReply {
    #[serde(rename = "type")]
    kind: String,
    id: Option<u64>,
}

impl HeartbeatReply {
    fn verify_not_rejected(&self) -> Result<(), Error> {
        if self.kind == "auth_invalid" {
            Err(Error::Rejected)
        } else {
            Ok(())
        }
    }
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
    let (mut socket, _) = connect_async(url.as_str()).await.map_err(upgrade_error)?;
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

fn upgrade_error(error: WebSocketError) -> Error {
    match error {
        // An EOF before the upgrade reply is not a refusal from the provider.
        WebSocketError::Protocol(ProtocolError::HandshakeIncomplete) => Error::Unreachable,
        WebSocketError::Http(response)
            if response.status().is_server_error()
                || matches!(response.status().as_u16(), 408 | 429) =>
        {
            Error::Unreachable
        }
        WebSocketError::Http(_) | WebSocketError::HttpFormat(_) | WebSocketError::Protocol(_) => {
            Error::RefusedUpgrade
        }
        _ => Error::Unreachable,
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
            // Reading queues the protocol-level pong; flush it even if no JSON command is pending.
            Message::Ping(_) => socket.flush().await.map_err(|_| Error::Unreachable)?,
            Message::Pong(_) => continue,
            Message::Close(_) => {
                // Try to flush the queued close acknowledgment without delaying disconnect.
                let _ = socket.flush().now_or_never();
                return Err(Error::Unreachable);
            }
            _ => return Err(Error::UnexpectedReply),
        }
    }
    Err(Error::Unreachable)
}
