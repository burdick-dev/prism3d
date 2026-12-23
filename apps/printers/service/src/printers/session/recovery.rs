mod memory;

use tokio::sync::oneshot;
use uuid::Uuid;

use super::{SendError, Session, Sessions, commands};
use crate::permissions::{Action, JobControl, SessionCaller};
use crate::printers::protocol::Live;
use crate::printers::recovery::{Error, Request, View};
use crate::printers::store;
pub(super) use memory::Memory;

pub(super) struct Command {
    intent: Intent,
    reply: oneshot::Sender<Result<View, Error>>,
}

enum Intent {
    Read {
        refresh: bool,
    },
    Send {
        caller: SessionCaller,
        request: Request,
    },
}

impl Sessions {
    pub(in crate::printers) async fn recovery(
        &self,
        id: Uuid,
        refresh: bool,
    ) -> Result<View, Error> {
        self.recovery_command(id, Intent::Read { refresh }).await
    }

    pub(in crate::printers) async fn recover(
        &self,
        id: Uuid,
        caller: SessionCaller,
        request: Request,
    ) -> Result<View, Error> {
        self.recovery_command(id, Intent::Send { caller, request })
            .await
    }

    async fn recovery_command(&self, id: Uuid, intent: Intent) -> Result<View, Error> {
        let commands = self.commands(id).map_err(|error| match error {
            SendError::NotWatched => Error::NotWatched,
            SendError::Forbidden => Error::Denied,
            SendError::Control(_) => Error::Unreachable,
        })?;
        let (reply, answer) = oneshot::channel();
        commands
            .send(commands::Command::Recovery(Command { intent, reply }))
            .await
            .map_err(|_closed| Error::Unreachable)?;
        // Dropping the request after the session received it is not proof it wasn't sent.
        answer.await.map_err(|_closed| Error::Unreachable)?
    }
}

impl Session {
    pub(super) async fn obey_recovery(&mut self, command: Command) {
        if command.reply.is_closed() {
            return;
        }
        let result = match command.intent {
            Intent::Read { refresh } => self.recovery_status(refresh).await,
            Intent::Send { caller, request } => self.send_recovery(caller, request).await,
        };
        let _ = command.reply.send(result);
    }

    async fn recovery_status(&mut self, refresh: bool) -> Result<View, Error> {
        let Live::Bambu(live) = &mut self.live else {
            return Ok(View::Unavailable);
        };
        if refresh {
            live.refresh_recovery().await?;
        }
        let current = binding(&self.pool, &self.printer).await?;
        let view = live.recovery(current.model);
        if matches!(&view, View::Offered { .. }) {
            commands::publish_if_current(&self.tasks, self.id, Error::Stale, || {
                self.recovery.forget(self.id);
                Ok(())
            })?;
        }
        Ok(view)
    }

    async fn send_recovery(
        &mut self,
        caller: SessionCaller,
        request: Request,
    ) -> Result<View, Error> {
        let Live::Bambu(live) = &mut self.live else {
            return Err(Error::Stale);
        };
        let current = binding(&self.pool, &self.printer).await?;
        if !matches!(
            live.recovery(current.model),
            View::Offered { offer, actions, .. } if offer == request.offer && actions.contains(&request.action)
        ) {
            return Err(Error::Stale);
        }
        live.refresh_recovery().await?;
        // Keep the binding, grant and exact login credential stable through the enqueue.
        // Never wait for pushall while holding these locks: its mode report may need the gate.
        let _gate = self.configuration.lock().await;
        let current = binding(&self.pool, &self.printer).await?;
        let mut tx = self.pool.begin().await.map_err(database)?;
        let action = Action::Operate {
            machine: self.id.into(),
            job: JobControl::Observed,
        };
        if caller
            .hold(&mut tx, action)
            .await
            .map_err(database)?
            .is_none()
        {
            return Err(Error::Denied);
        }
        let result = commands::publish_if_current(&self.tasks, self.id, Error::Stale, || {
            self.recovery
                .record(&current, || live.recover(current.model, request))
        });
        if result.is_ok() {
            tracing::info!(printer = %self.id, actor = %Uuid::from(caller.profile_id), action = ?request.action, "recovery request queued");
        }
        // No DB writes: dropping the transaction releases the permission locks.
        result
    }
}

async fn binding(
    pool: &sqlx::PgPool,
    printer: &store::Connection,
) -> Result<store::Connection, Error> {
    store::connection(pool, printer.id)
        .await
        .map_err(database)?
        .filter(|current| current.revision == printer.revision)
        .ok_or(Error::Stale)
}

fn database(error: sqlx::Error) -> Error {
    tracing::warn!(%error, "could not check printer recovery authorization");
    Error::Database
}
