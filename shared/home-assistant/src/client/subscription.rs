//! Watch for changes, not readings. An event is only a hint to recheck the
//! registry and current state; it does not establish which device owns an entity.

use std::time::Duration;

use serde::Deserialize;
use serde_json::json;
use tokio::time::timeout;

use super::{
    Connect, DEADLINE, Error, HeartbeatReply, PONG_DEADLINE, Socket, receive, send,
    successful_reply,
};

const SUBSCRIPTION: u32 = 1;
const HEARTBEAT: Duration = Duration::from_secs(15);

/// A subscribed socket that supplies change hints, not observation evidence.
pub struct Subscription(Socket);

impl Subscription {
    /// Subscribe to state-change events.
    ///
    /// # Errors
    /// Returns an authentication, connection or subscription failure.
    pub async fn connect(connection: &impl Connect) -> Result<Self, Error> {
        timeout(DEADLINE, async {
            let mut socket = connection.socket().await?;
            send(
                &mut socket,
                json!({"id": SUBSCRIPTION, "type": "subscribe_events", "event_type": "state_changed"}),
            )
            .await?;
            successful_reply::<serde::de::IgnoredAny>(&mut socket, SUBSCRIPTION).await?;
            Ok(Self(socket))
        })
        .await
        .or(Err(Error::Unreachable))?
    }

    /// Listen for hints while the socket remains healthy.
    ///
    /// # Errors
    /// Returns the transport, heartbeat or provider error that ended the subscription.
    pub async fn listen(mut self, mut changed: impl FnMut(&str)) -> Result<(), Error> {
        let mut id = u64::from(SUBSCRIPTION);
        loop {
            // A busy event stream must not postpone the heartbeat. Keep processing
            // events while waiting for the matching pong, too.
            if let Ok(result) = timeout(HEARTBEAT, self.read(None, &mut changed)).await {
                return result;
            }
            id += 1;
            timeout(PONG_DEADLINE, async {
                send(&mut self.0, json!({"id": id, "type": "ping"})).await?;
                self.read(Some(id), &mut changed).await
            })
            .await
            .map_err(|_elapsed| Error::HeartbeatTimedOut)??;
        }
    }

    async fn read(
        &mut self,
        ping: Option<u64>,
        changed: &mut impl FnMut(&str),
    ) -> Result<(), Error> {
        loop {
            let message: Message = receive(&mut self.0).await?;
            message.reply.verify_not_rejected()?;
            match (message.reply.kind.as_str(), message.reply.id, message.event) {
                ("pong", Some(id), _) if ping == Some(id) => return Ok(()),
                ("event", Some(id), Some(event))
                    if id == u64::from(SUBSCRIPTION) && event.event_type == "state_changed" =>
                {
                    changed(&event.data.entity_id);
                }
                _ => {}
            }
        }
    }
}

#[derive(Deserialize)]
struct Message {
    #[serde(flatten)]
    reply: HeartbeatReply,
    event: Option<Event>,
}

#[derive(Deserialize)]
struct Event {
    event_type: String,
    data: Change,
}

#[derive(Deserialize)]
struct Change {
    entity_id: String,
}
