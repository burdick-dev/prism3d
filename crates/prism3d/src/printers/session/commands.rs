//! Requests the printer session can handle between its polls.

use std::time::Duration;

use tokio::sync::{mpsc, oneshot};
use tokio::time::timeout;
use uuid::Uuid;

use super::{SendError, Session, Sessions};
use crate::printers::power_off::{Proof, Refusal};
use crate::printers::protocol::{Control, ControlError};

#[cfg(test)]
mod tests;

pub(super) enum Command {
    Control {
        control: Control,
        reply: oneshot::Sender<Result<(), ControlError>>,
    },
    CheckPowerOff(oneshot::Sender<Result<Proof, Refusal>>),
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
            .send(Command::Control { control, reply })
            .await
            .map_err(|_| SendError::NotWatched)?;
        answer
            .await
            .map_err(|_| SendError::NotWatched)?
            .map_err(SendError::Control)
    }

    /// A fresh report for this manual power-off, never a persisted dashboard reading.
    pub(crate) async fn check_power_off(&self, id: Uuid) -> Result<Proof, Refusal> {
        let commands = self.commands(id).ok_or(Refusal::Unavailable)?;
        let (reply, answer) = oneshot::channel();
        timeout(Duration::from_secs(5), async {
            commands
                .send(Command::CheckPowerOff(reply))
                .await
                .map_err(|_| Refusal::Unavailable)?;
            answer.await.map_err(|_| Refusal::Unavailable)?
        })
        .await
        .map_err(|_| Refusal::Unavailable)?
    }
}

impl Session {
    pub(super) async fn obey(&mut self, command: Command) {
        match command {
            Command::Control { control, reply } => {
                let result = self
                    .live
                    .control(&self.http, self.printer.target(), control.clone())
                    .await;
                if let Err(error) = result {
                    tracing::warn!(printer = %self.id, ?control, ?error, "control failed");
                }
                let _ = reply.send(result);
            }
            Command::CheckPowerOff(mut reply) => {
                let check = self
                    .printer
                    .protocol
                    .check_power_off(&self.http, self.printer.target());
                tokio::select! {
                    biased;
                    () = reply.closed() => {}
                    result = check => match result {
                        Ok(()) => {
                            let (lease, released) = oneshot::channel();
                            if reply.send(Ok(Proof::new(self.printer.clone(), lease))).is_ok() {
                                // The caller bounds DB checks and HA dispatch/acknowledgement.
                                // Don't expire this wait independently while a send is in flight.
                                let _ = released.await;
                            }
                        }
                        Err(refusal) => {
                            let _ = reply.send(Err(refusal));
                        }
                    },
                }
            }
        }
    }
}
