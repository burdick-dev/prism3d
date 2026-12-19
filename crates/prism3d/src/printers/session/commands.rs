//! Requests the printer session can handle between its polls.

use tokio::sync::{mpsc, oneshot};
use uuid::Uuid;

use super::{SendError, Session, Sessions};
use crate::printers::protocol::{Control, ControlError};
use crate::printers::store;

pub(super) struct Command {
    control: Control,
    automatic: bool,
    reply: oneshot::Sender<Result<(), ControlError>>,
}

impl Sessions {
    fn commands(&self, id: Uuid) -> Option<mpsc::Sender<Command>> {
        let tasks = self.tasks.lock().expect("printer sessions");
        tasks.get(&id).map(|handle| handle.commands.clone())
    }

    /// Asks a printer's session to send a control, and waits for the printer's answer.
    pub async fn send(&self, id: Uuid, control: Control) -> Result<(), SendError> {
        self.send_control(id, control, false).await
    }

    pub(in crate::printers) async fn send_control(
        &self,
        id: Uuid,
        control: Control,
        automatic: bool,
    ) -> Result<(), SendError> {
        let commands = self.commands(id).ok_or(SendError::NotWatched)?;
        let (reply, answer) = oneshot::channel();
        commands
            .send(Command {
                control,
                automatic,
                reply,
            })
            .await
            .map_err(|_| SendError::NotWatched)?;
        answer
            .await
            .map_err(|_| SendError::NotWatched)?
            .map_err(SendError::Control)
    }
}

impl Session {
    pub(super) async fn obey(
        &mut self,
        Command {
            control,
            automatic,
            reply,
        }: Command,
    ) {
        let result = self.send_control(control.clone(), automatic).await;
        if let Err(error) = result {
            tracing::warn!(printer = %self.id, ?control, ?error, "control failed");
        }
        let _ = reply.send(result);
    }

    async fn send_control(
        &mut self,
        control: Control,
        automatic: bool,
    ) -> Result<(), ControlError> {
        let target = self.printer.target();
        if !self.live.refresh_before_control(target).await? {
            return self.live.control(&self.http, target, control).await;
        }
        let _gate = self.configuration.lock().await;
        let manual = store::manual_for(&self.pool, &self.printer)
            .await
            .map_err(|error| {
                tracing::warn!(printer = %self.id, %error, "Bambu permission could not be read");
                ControlError::Unreachable
            })?
            .ok_or(ControlError::Unreachable)?;
        let tasks = self.tasks.lock().expect("printer sessions");
        if !self.is_current(&tasks) {
            return Err(ControlError::Unreachable);
        }
        self.live.publish_bambu_control(control, automatic, manual)
    }
}
