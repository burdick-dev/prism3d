//! Requests the printer session can handle between its polls.

use tokio::sync::{mpsc, oneshot};
use uuid::Uuid;

use super::{SendError, Session, Sessions};
use crate::printers::protocol::{Control, ControlError};

pub(super) struct Command {
    control: Control,
    reply: oneshot::Sender<Result<(), ControlError>>,
}

impl Sessions {
    fn commands(&self, id: Uuid) -> Option<mpsc::Sender<Command>> {
        let tasks = self.tasks.lock().expect("printer sessions");
        tasks.get(&id).map(|handle| handle.commands.clone())
    }

    /// Asks a printer's session to send a control, and waits for the printer's answer.
    pub async fn send(&self, id: Uuid, control: Control) -> Result<(), SendError> {
        let commands = self.commands(id).ok_or(SendError::NotWatched)?;
        let (reply, answer) = oneshot::channel();
        commands
            .send(Command { control, reply })
            .await
            .map_err(|_| SendError::NotWatched)?;
        answer
            .await
            .map_err(|_| SendError::NotWatched)?
            .map_err(SendError::Control)
    }
}

impl Session {
    pub(super) async fn obey(&mut self, Command { control, reply }: Command) {
        let result = self
            .live
            .control(&self.http, self.printer.target(), control.clone())
            .await;
        if let Err(error) = result {
            tracing::warn!(printer = %self.id, ?control, ?error, "control failed");
        }
        let _ = reply.send(result);
    }
}
