//! Requests the printer session can handle between its polls.

use tokio::sync::{mpsc, oneshot};
use uuid::Uuid;

use super::{SendError, Session, Sessions, Tasks};
use crate::printers::protocol::{Control, ControlError, Live};
use crate::printers::store;

pub(super) enum Command {
    Control {
        control: Control,
        automatic: bool,
        reply: oneshot::Sender<Result<(), ControlError>>,
    },
    Recovery(super::recovery::Command),
}

impl Sessions {
    pub(super) fn commands(&self, id: Uuid) -> Result<mpsc::Sender<Command>, SendError> {
        let tasks = self
            .tasks
            .lock()
            .map_err(|_| SendError::Control(ControlError::Unreachable))?;
        tasks
            .get(&id)
            .map(|handle| handle.commands.clone())
            .ok_or(SendError::NotWatched)
    }

    /// Asks a printer's session to send a control, and waits for the printer's answer.
    pub async fn send(&self, id: Uuid, control: Control) -> Result<(), SendError> {
        self.send_control(id, control, false).await
    }

    pub(in crate::printers) async fn send_automatic(
        &self,
        id: Uuid,
        control: Control,
    ) -> Result<(), SendError> {
        self.send_control(id, control, true).await
    }

    async fn send_control(
        &self,
        id: Uuid,
        control: Control,
        automatic: bool,
    ) -> Result<(), SendError> {
        let commands = self.commands(id)?;
        let (reply, answer) = oneshot::channel();
        commands
            .send(Command::Control {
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
    pub(super) async fn obey(&mut self, command: Command) {
        match command {
            Command::Recovery(command) => self.obey_recovery(command).await,
            Command::Control {
                control,
                automatic,
                reply,
            } => {
                let result = self.send_control(control.clone(), automatic).await;
                if let Err(error) = result {
                    tracing::warn!(printer = %self.id, ?control, ?error, "control failed");
                }
                let _ = reply.send(result);
            }
        }
    }

    async fn send_control(
        &mut self,
        control: Control,
        automatic: bool,
    ) -> Result<(), ControlError> {
        let target = self.printer.target();
        let Live::Bambu(live) = &mut self.live else {
            return self.live.control(&self.http, target, control).await;
        };
        live.refresh_before_control(target).await?;
        let _gate = self.configuration.lock().await;
        let manual = store::manual_for(&self.pool, &self.printer)
            .await
            .map_err(|error| {
                tracing::warn!(printer = %self.id, %error, "Bambu permission could not be read");
                ControlError::Unreachable
            })?
            .ok_or(ControlError::Unreachable)?;
        publish_if_current(&self.tasks, self.id, ControlError::Unreachable, || {
            live.control(control, automatic, manual)
        })
    }
}

/// Keep the registration locked through the publish; stopping or replacing a session must win or
/// lose the race with the publish, not happen between the registration check and the publish.
pub(super) fn publish_if_current<T, E>(
    tasks: &Tasks,
    id: Uuid,
    failure: E,
    publish: impl FnOnce() -> Result<T, E>,
) -> Result<T, E> {
    let Ok(tasks) = tasks.lock() else {
        return Err(failure);
    };
    if Session::is_current(&tasks, id) {
        publish()
    } else {
        Err(failure)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::printers::session::Handle;

    fn unexpected_publish() -> Result<(), ControlError> {
        panic!("a retired session published a command")
    }

    #[tokio::test]
    async fn a_replaced_session_cannot_publish() {
        let sessions = Sessions::default();
        let id = Uuid::new_v4();
        let (commands, _inbox) = mpsc::channel(1);
        sessions.tasks.lock().expect("test registry").insert(
            id,
            Handle {
                task: tokio::spawn(std::future::pending()),
                commands,
            },
        );
        let tasks = sessions.tasks.clone();
        let result = tokio::spawn(async move {
            publish_if_current(&tasks, id, ControlError::Unreachable, unexpected_publish)
        })
        .await
        .expect("session fails closed without calling publish");
        sessions.stop(id);
        assert_eq!(result, Err(ControlError::Unreachable));
    }

    #[tokio::test]
    async fn a_poisoned_registry_refuses_a_control_without_panicking() {
        let sessions = Sessions::default();
        let tasks = sessions.tasks.clone();
        let broken = std::thread::spawn(move || {
            let _registry = tasks.lock().expect("test registry starts healthy");
            panic!("session registration failed");
        });
        assert!(broken.join().is_err());

        assert_eq!(
            sessions.send(Uuid::new_v4(), Control::LightOn).await,
            Err(SendError::Control(ControlError::Unreachable))
        );
        assert_eq!(
            publish_if_current(
                &sessions.tasks,
                Uuid::new_v4(),
                ControlError::Unreachable,
                unexpected_publish
            ),
            Err(ControlError::Unreachable)
        );
    }
}
