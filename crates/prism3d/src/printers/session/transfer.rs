//! Serialize file transfer with polls and controls on the selected printer.
use std::time::Duration;

use tokio::sync::oneshot;
use uuid::Uuid;

use super::{Session, Sessions, commands};
use crate::printers::{moonraker, protocol::Live};
use crate::production::{Error, Staged, Transfer};

pub(super) struct Command {
    transfer: Transfer,
    reply: oneshot::Sender<Result<Staged, Error>>,
}

impl Sessions {
    pub(crate) async fn stage(&self, id: Uuid, transfer: Transfer) -> Result<Staged, Error> {
        let commands = self.commands(id).map_err(|_| Error::Unavailable)?;
        let (reply, answer) = oneshot::channel();
        commands
            .try_send(commands::Command::Stage(Command { transfer, reply }))
            .map_err(|_| Error::Unavailable)?;
        answer.await.map_err(|_| Error::Unverified)?
    }
}

impl Session {
    pub(super) async fn obey_stage(&self, command: Command) {
        let result = tokio::time::timeout(Duration::from_secs(30), self.stage_file(&command))
            .await
            .unwrap_or(Err(Error::Unverified));
        let _ = command.reply.send(result);
    }

    async fn stage_file(&self, command: &Command) -> Result<Staged, Error> {
        let transfer = &command.transfer;
        if command.reply.is_closed()
            || !transfer.matches(self.printer.revision, self.printer.model.id)
        {
            return Err(Error::Conflict);
        }
        let Live::Moonraker(_) = &self.live else {
            return Err(Error::Unsupported);
        };
        let device = moonraker::FileTransfer::new(self.printer.target())?;
        // Don't block revocation during the live probe. Check the session,
        // job and grants again after it returns and before the network write.
        device.check_idle().await?;
        if command.reply.is_closed() {
            return Err(Error::Conflict);
        }
        let (guard, id, fresh) = transfer.reserve(&self.pool).await?;
        if command.reply.is_closed() {
            return Err(Error::Conflict);
        }
        if fresh {
            let result = device
                .upload(id, transfer.bytes.clone(), &transfer.checksum)
                .await;
            if matches!(result, Err(Error::UnexpectedPrint)) {
                transfer.flag_unexpected_print(guard).await?;
                return Err(Error::UnexpectedPrint);
            }
            result?;
        }
        device.verify(id, &transfer.bytes).await?;
        drop(guard);
        Ok(if fresh {
            Staged::Uploaded
        } else {
            Staged::Present
        })
    }
}
