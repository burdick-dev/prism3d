//! Requests the printer session can handle between its polls.

use tokio::sync::{mpsc, oneshot};
use uuid::Uuid;

use super::{Handle, Session, Sessions, Tasks, transfer};
use crate::permissions::{self, Action, Job};
use crate::printers::protocol::{Control, ControlError, JobScope, Live};
use crate::printers::store;
use crate::sign_in;

#[derive(Debug, PartialEq, Eq)]
pub enum SendError {
    Forbidden,
    /// No session is running for that printer, because it is not saved or was removed.
    NotWatched,
    Control(ControlError),
}

impl From<ControlError> for SendError {
    fn from(error: ControlError) -> Self {
        Self::Control(error)
    }
}

pub(super) enum Command {
    Control(ControlCommand),
    Recovery(super::recovery::Command),
}

pub(super) struct ControlCommand {
    control: Control,
    automatic: bool,
    caller: sign_in::AuthenticatedSession,
    reply: oneshot::Sender<Result<(), SendError>>,
}

impl ControlCommand {
    /// The worker owns the lock until dispatch finishes, even if the HTTP
    /// request disappears. A queued request holds no database connection.
    async fn authorize(
        &self,
        pool: &sqlx::PgPool,
        id: Uuid,
    ) -> Result<(sqlx::PgTransaction<'static>, JobScope), SendError> {
        let mut tx = pool.begin().await.map_err(unavailable)?;
        // A delayed transport command must not interrupt a new, unowned print.
        let actor = match self.control {
            Control::Pause | Control::Resume | Control::Stop => {
                permissions::hold_grant(&mut tx, &self.caller, Action::Administer).await
            }
            _ => crate::printers::access::hold_operation(&self.caller, id, &mut tx).await,
        }
        .map_err(unavailable)?
        .ok_or(SendError::Forbidden)?;
        if self.reply.is_closed() {
            return Err(SendError::Forbidden);
        }
        let scope = if actor.allows(Action::Operate {
            printer: id,
            job: Job::Observed,
        }) {
            JobScope::Any
        } else {
            JobScope::IdleOnly
        };
        Ok((tx, scope))
    }
}

fn unavailable(error: sqlx::Error) -> ControlError {
    tracing::warn!(%error, "could not verify printer control permissions");
    ControlError::Unreachable
}

impl Sessions {
    pub(super) fn commands(&self, id: Uuid) -> Result<mpsc::Sender<Command>, SendError> {
        let tasks = self
            .tasks
            .lock()
            .map_err(|_poisoned| SendError::Control(ControlError::Unreachable))?;
        tasks
            .get(&id)
            .map(|handle| handle.commands.clone())
            .ok_or(SendError::NotWatched)
    }

    /// Asks a printer's session to send a control, and waits for the printer's answer.
    pub(in crate::printers) async fn send(
        &self,
        id: Uuid,
        control: Control,
        automatic: bool,
        caller: sign_in::AuthenticatedSession,
    ) -> Result<(), SendError> {
        let commands = self.commands(id)?;
        let (reply, answer) = oneshot::channel();
        commands
            .send(Command::Control(ControlCommand {
                control,
                automatic,
                caller,
                reply,
            }))
            .await
            .map_err(|_closed| SendError::NotWatched)?;
        answer.await.map_err(|_closed| SendError::NotWatched)?
    }
}

impl Session {
    pub(super) fn spawn(self) -> Handle {
        let (commands, inbox) = mpsc::channel(8);
        // Bulk transfers cannot fill the operator control queue.
        let (transfers, files) = mpsc::channel(2);
        let task = tokio::spawn(self.run(inbox, files));
        Handle {
            task,
            commands,
            transfers,
            bed_changes: tokio::sync::watch::channel(()).0,
        }
    }

    pub(super) async fn wait_for_work(
        &mut self,
        inbox: &mut mpsc::Receiver<Command>,
        transfers: &mut mpsc::Receiver<transfer::Command>,
    ) {
        tokio::select! {
            biased;
            Some(command) = inbox.recv() => self.obey(command).await,
            Some(file) = transfers.recv() => self.obey_stage(file, inbox).await,
            () = tokio::time::sleep(self.every) => {}
        }
    }

    pub(super) async fn obey(&mut self, command: Command) {
        let command = match command {
            Command::Recovery(command) => return self.obey_recovery(command).await,
            Command::Control(command) => command,
        };
        if command.reply.is_closed() {
            return;
        }
        let result = self.send_control(&command).await;
        if let Err(error) = &result {
            tracing::warn!(printer = %self.id, control = ?command.control, ?error, "control failed");
        }
        let _ = command.reply.send(result);
    }

    async fn send_control(&mut self, command: &ControlCommand) -> Result<(), SendError> {
        let target = self.printer.target();
        let Live::Bambu(live) = &mut self.live else {
            let (_guard, scope) = command.authorize(&self.pool, self.id).await?;
            // Invalidate outstanding U1 reviews before a conflicting control
            // reaches the wire, even if the printer never replies to it.
            if self.printer.model.is_snapmaker_u1()
                && matches!(
                    command.control,
                    Control::Stop
                        | Control::Pause
                        | Control::Resume
                        | Control::Home
                        | Control::Jog { .. }
                        | Control::SetTemperature { .. }
                )
            {
                self.invalidate_bed();
            }
            return Ok(self
                .live
                .control(&self.http, target, command.control.clone(), scope)
                .await?);
        };
        live.refresh_before_control(target).await?;
        let _gate = self.configuration.lock().await;
        let (mut tx, scope) = command.authorize(&self.pool, self.id).await?;
        let manual = store::manual_for(&mut *tx, &self.printer)
            .await
            .map_err(unavailable)?
            .ok_or(ControlError::Unreachable)?;
        Ok(publish_if_current(
            &self.tasks,
            self.id,
            ControlError::Unreachable,
            || live.control(command.control.clone(), command.automatic, manual, scope),
        )?)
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
    use crate::printers::recovery::Error as RecoveryError;

    fn unexpected_publish() -> Result<(), ControlError> {
        panic!("a retired session published a command")
    }

    fn register_inbox(sessions: &Sessions, id: Uuid) -> mpsc::Receiver<Command> {
        let (commands, inbox) = mpsc::channel(1);
        sessions.tasks.lock().unwrap().insert(
            id,
            Handle {
                task: tokio::spawn(std::future::pending()),
                commands,
                transfers: mpsc::channel(1).0,
                bed_changes: tokio::sync::watch::channel(()).0,
            },
        );
        inbox
    }

    #[tokio::test]
    async fn recovery_distinguishes_a_lost_worker_from_an_unwatched_printer() {
        let sessions = Sessions::default();
        let id = Uuid::new_v4();
        let mut inbox = register_inbox(&sessions, id);
        let request = sessions.recovery(id, true);
        tokio::pin!(request);
        // The worker received the request but disappeared before replying.
        tokio::select! {
            command = inbox.recv() => assert!(matches!(command, Some(Command::Recovery(_)))),
            _ = &mut request => panic!("recovery finished before dispatch"),
        }
        assert_eq!(request.await, Err(RecoveryError::Unreachable));
        drop(inbox);
        assert_eq!(
            sessions.recovery(id, false).await,
            Err(RecoveryError::Unreachable)
        );
        sessions.stop(id);
        assert_eq!(
            sessions.recovery(id, false).await,
            Err(RecoveryError::NotWatched)
        );
    }

    #[tokio::test]
    async fn a_queued_control_rechecks_the_original_session_at_dispatch() -> Result<(), sqlx::Error>
    {
        let db = test_support::postgres().await;
        crate::migrate(&db.pool).await.expect("migrate");
        let profile = Uuid::new_v4();
        sqlx::query("insert into profiles (id, name, workshop_role) values ($1, 'Ada', 'admin')")
            .bind(profile)
            .execute(&db.pool)
            .await?;
        let link: Uuid = sqlx::query_scalar(
            "insert into profile_sign_ins (profile_id, issuer, subject, provider_name)
             values ($1,'https://issuer.test','ada','Test') returning link_id",
        )
        .bind(profile)
        .fetch_one(&db.pool)
        .await?;
        let caller = serde_json::from_value(serde_json::json!({
            "profile_id":profile, "version":0, "exp":u64::MAX,
            "way":{"Linked":{"provider":Uuid::new_v4(),"link":link}}
        }))
        .unwrap();
        let sessions = Sessions::default();
        let id = Uuid::new_v4();
        let mut inbox = register_inbox(&sessions, id);
        let request = sessions.send(id, Control::Stop, false, caller);
        tokio::pin!(request);
        let command = tokio::select! {
            command = inbox.recv() => command.unwrap(),
            _ = &mut request => panic!("request finished before dispatch"),
        };
        let Command::Control(command) = command else {
            panic!("expected control")
        };
        // The command was valid at enqueue. Revocation need not wait for a busy worker.
        drop(command.authorize(&db.pool, id).await.expect("authorized"));
        sqlx::query("update profiles set access_version=access_version+1 where id=$1")
            .bind(profile)
            .execute(&db.pool)
            .await?;
        assert!(matches!(
            command.authorize(&db.pool, id).await,
            Err(SendError::Forbidden)
        ));
        sessions.stop(id);
        Ok(())
    }

    #[tokio::test]
    async fn a_replaced_session_cannot_publish() {
        let sessions = Sessions::default();
        let id = Uuid::new_v4();
        let _inbox = register_inbox(&sessions, id);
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
            sessions.commands(Uuid::new_v4()).unwrap_err(),
            SendError::Control(ControlError::Unreachable)
        );
        assert_eq!(
            sessions.recovery(Uuid::new_v4(), true).await,
            Err(RecoveryError::Unreachable)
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
